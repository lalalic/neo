//! Private local Studio broker. Transport authentication is the caller's
//! responsibility. No provider calls, public file URLs, or 3D operations.
use crate::{
    api,
    studio_files::{Stored, StudioFiles, PREVIEW_TTL, SOURCE_TTL},
    worker::{new_id, WorkerError},
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path};

mod standard;
mod style;
use standard::Prepared;

type Result<T> = std::result::Result<T, WorkerError>;
const MARKER: &str = "neo-sprite-openai-2d-staged-v1";
struct Source {
    file: Stored,
    expires: i64,
}
struct Preview {
    file: Stored,
    expires: i64,
    artifact: String,
    lease: Value,
    receipt: String,
    approved: bool,
}

pub struct Studio {
    files: StudioFiles,
    prepared: HashMap<String, Prepared>,
    sources: HashMap<String, Source>,
    previews: HashMap<String, Preview>,
}

fn reject(status: u16, message: &'static str) -> WorkerError {
    WorkerError::Reject(status, message)
}

fn identifier(value: &Value, prefix: &str, count: usize) -> bool {
    value
        .as_str()
        .and_then(|s| s.strip_prefix(prefix))
        .is_some_and(|s| {
            s.len() == count
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

impl Studio {
    /// Invoked only behind the owner session and same-origin gate.
    pub(crate) fn request(
        &mut self,
        db: &mut Connection,
        body: &Value,
        at: i64,
    ) -> Result<(u16, Value)> {
        let count = body.as_object().map_or(0, |m| m.len());
        if matches!(body["action"].as_str(), Some("generate" | "prepare")) {
            let prepared = body["action"] == "prepare";
            if !prepared && count != 2
                || prepared
                    && body.as_object().is_some_and(|fields| {
                        fields.keys().any(|key| {
                            !matches!(
                                key.as_str(),
                                "action"
                                    | "pngBase64"
                                    | "requestKey"
                                    | "visualStyle"
                                    | "customStyle"
                                    | "instructions"
                            )
                        })
                    })
            {
                return Err(reject(422, "Invalid selected-photo request"));
            }
            let request_key = if let Some(value) = body.get("requestKey") {
                Some(
                    value
                        .as_str()
                        .filter(|s| standard::valid_request_key(s))
                        .ok_or_else(|| reject(422, "Invalid selected-photo request key"))?,
                )
            } else {
                None
            };
            let data = body["pngBase64"]
                .as_str()
                .filter(|s| s.len() <= 1_398_104)
                .ok_or_else(|| reject(422, "Expected the selected still"))?;
            let png = STANDARD
                .decode(data)
                .map_err(|_| reject(422, "Invalid still"))?;
            if png.is_empty()
                || png.len() > crate::studio_files::SOURCE_MAX
                || STANDARD.encode(&png) != data
            {
                return Err(reject(422, "Invalid still"));
            }
            // The old installed NeoX may still request "generate" during
            // staged rollout. The new client uses a file-only preparation
            // and then the regular Responses route.
            if body["action"] == "prepare" {
                let prompt = standard::ClientPrompt::from_request(body)?;
                return Ok((200, self.prepare(db, &png, request_key, prompt, at)?));
            }
            let r = self.queue(db, &png, at)?;
            return Ok((202, json!({"id":r["id"],"status":"queued"})));
        }
        if !identifier(&body["responseId"], "resp_dots_", 48) {
            return Err(reject(422, "Invalid concept request ID"));
        }
        let id = body["responseId"].as_str().expect("validated identity");
        let result = match body["action"].as_str() {
            Some("status") if count == 2 => self.status(db, id, at)?,
            Some("cancel") if count == 2 => self.cancel(db, id, at)?,
            Some("approve")
                if count == 4
                    && identifier(&body["artifactId"], "spv_", 48)
                    && identifier(&body["sha256"], "", 64) =>
            {
                self.approve(
                    db,
                    id,
                    body["artifactId"].as_str().expect("validated artifact"),
                    body["sha256"].as_str().expect("validated checksum"),
                    at,
                )?
            }
            _ => return Err(reject(422, "Invalid Sprite concept action")),
        };
        Ok((200, result))
    }

    pub fn new(root: &Path) -> Result<Self> {
        Ok(Self {
            files: StudioFiles::new(root)?,
            prepared: HashMap::new(),
            sources: HashMap::new(),
            previews: HashMap::new(),
        })
    }

    pub fn reap(&mut self, db: &mut Connection, at: i64) -> Result<Vec<Value>> {
        let files = &self.files;
        self.prepared.retain(|_, draft| {
            let keep =
                draft.source.expires > at && files.validated_source(&draft.source.file).is_ok();
            if !keep {
                let _ = files.remove_source(&draft.source.file);
            }
            keep
        });
        let rows = api::sweep_studio(db, at, |id| {
            self.sources.get(id).is_some_and(|source| {
                source.expires > at && files.validated_source(&source.file).is_ok()
            })
        })?;
        self.sources.retain(|id, entry| {
            let keep = rows.iter().any(|row| {
                row["id"] == *id
                    && (!api::terminal(row)
                        || (!row["referenceAuthorization"].is_null()
                            && row["status"] == "completed"
                            && entry.expires > at
                            && !self.previews.contains_key(id)))
            });
            if !keep {
                let _ = files.remove_source(&entry.file);
            }
            keep
        });
        self.previews.retain(|id, entry| {
            let keep = entry.expires > at
                && rows.iter().any(|row| {
                    row["id"] == *id
                        && (row["status"] == "in_progress"
                            || (row["status"] == "completed" && row["result"] == entry.receipt))
                });
            if !keep {
                let _ = files.remove_preview(&entry.file);
            }
            keep
        });
        let active = || {
            self.sources
                .values()
                .chain(self.prepared.values().map(|d| &d.source))
        };
        let mut paths: Vec<_> = active().map(|x| x.file.path()).collect();
        let outputs: Vec<_> = active()
            .map(|x| files.output_path(&x.file))
            .collect::<crate::Result<_>>()?;
        paths.extend(outputs.iter().map(|x| x.as_path()));
        paths.extend(self.previews.values().map(|x| x.file.path()));
        files.sweep_orphans(&paths, at)?;
        Ok(rows)
    }

    fn selected_photo(&self, png: &[u8]) -> Result<Stored> {
        self.files.source(png).map_err(|error| match error {
            crate::StoreError::Invalid(ref msg)
                if msg == "expected one normalized 480 by 480 PNG" =>
            {
                reject(422, "Expected one normalized 480 by 480 PNG")
            }
            crate::StoreError::Invalid(ref msg) if msg == "private Studio area is at capacity" => {
                reject(507, "Private Sprite photo area is at capacity")
            }
            _ => error.into(),
        })
    }

    pub fn queue(&mut self, db: &mut Connection, png: &[u8], at: i64) -> Result<Value> {
        self.reap(db, at)?;
        let file = self.selected_photo(png)?;
        match api::queue_studio(db, at) {
            Ok(receipt) => {
                let id = receipt["id"].as_str().expect("internal Studio identity");
                self.sources.insert(
                    id.into(),
                    Source {
                        file,
                        expires: at.saturating_add(SOURCE_TTL),
                    },
                );
                Ok(receipt)
            }
            Err(e) => {
                self.files.remove_source(&file)?;
                Err(e)
            }
        }
    }

    pub fn poll(&mut self, db: &mut Connection, args: &Value, at: i64) -> Result<Value> {
        self.reap(db, at)?;
        api::worker_poll_scoped(db, args, at, |row, wire| {
            let source = self
                .sources
                .get(row["id"].as_str().unwrap_or_default())
                .ok_or_else(|| reject(409, "Private Studio source is unavailable"))?;
            self.files.validated_source(&source.file)?;
            let path = self.files.output_path(&source.file)?;
            wire["job"]["photo"] = json!({"localPath":source.file.path(),"size":source.file.size(),
                "sha256":source.file.sha(),"expiresAt":source.expires});
            wire["job"]["concept"] = json!({"provider":"openai-imagegen",
                "outputLocalPath":path,"completeText":MARKER});
            wire["guidance"] = format!("{} For this Studio concept only, use the exact selected source. Do not send it to any provider without specific owner approval and an authorized transfer capability. Do not substitute other tools or paths. If those requirements are not met, report failed. Submit the exact completion marker only for a verified staged PNG; do not paste bytes or paths into output.", wire["guidance"].as_str().unwrap_or_default()).into();
            Ok(())
        })
    }

    pub fn report(&mut self, db: &mut Connection, args: &Value, at: i64) -> Result<Value> {
        self.reap(db, at)?;
        let result = api::worker_report_scoped(db, args, at, |row, payload| {
            if payload["text"] != MARKER {
                return Err(reject(
                    409,
                    "No matching verified concept artifact for this response",
                ));
            }
            let id = row["id"].as_str().expect("internal Studio identity");
            let source = self
                .sources
                .get(id)
                .ok_or_else(|| reject(409, "Private Studio source is unavailable"))?;
            if !self.previews.contains_key(id) {
                let artifact = format!("spv_{}", new_id()?);
                let receipt = format!(r#"{{"type":"sprite.concept","artifact_id":"{artifact}"}}"#);
                let file = self.files.stage_output(&source.file).map_err(|_| {
                    reject(
                        409,
                        "No matching verified concept artifact for this response",
                    )
                })?;
                self.previews.insert(
                    id.into(),
                    Preview {
                        file,
                        expires: at.saturating_add(PREVIEW_TTL),
                        artifact,
                        lease: payload["leaseId"].clone(),
                        receipt,
                        approved: false,
                    },
                );
            }
            let preview = &self.previews[id];
            if preview.lease != payload["leaseId"]
                || self.files.read_preview(&preview.file).is_err()
            {
                return Err(reject(
                    409,
                    "No matching verified concept artifact for this response",
                ));
            }
            Ok(preview.receipt.clone().into())
        })?;
        self.reap(db, at)?;
        Ok(result)
    }

    pub fn status(&mut self, db: &mut Connection, id: &str, at: i64) -> Result<Value> {
        let rows = self.reap(db, at)?;
        let row = rows
            .iter()
            .find(|r| r["id"] == id)
            .ok_or_else(|| reject(404, "Unknown Sprite concept request"))?;
        if row["status"] != "completed" {
            return Ok(json!({"id":id,"status":row["status"]}));
        }
        if !row["referenceAuthorization"].is_null() && !self.previews.contains_key(id) {
            self.materialize_standard(id, row, at)?;
            self.reap(db, at)?;
        }
        let preview = self
            .previews
            .get(id)
            .ok_or_else(|| reject(404, "Sprite concept expired"))?;
        let bytes = self
            .files
            .read_preview(&preview.file)
            .map_err(|_| reject(404, "Private concept preview is unavailable"))?;
        Ok(
            json!({"id":id,"status":"completed","artifactId":preview.artifact,"sha256":preview.file.sha(),
            "previewPNG":STANDARD.encode(bytes),"approved":preview.approved}),
        )
    }

    pub fn cancel(&mut self, db: &mut Connection, id: &str, at: i64) -> Result<Value> {
        self.reap(db, at)?;
        if !self.sources.contains_key(id) {
            return Err(reject(404, "No active Sprite photo request"));
        }
        api::model_request(db, &json!({"action":"cancel","id":id}), at)?;
        if let Some(source) = self.sources.remove(id) {
            self.files.remove_source(&source.file)?;
        }
        self.reap(db, at)?;
        Ok(json!({"id":id,"status":"cancelled"}))
    }

    pub fn approve(
        &mut self,
        db: &mut Connection,
        id: &str,
        artifact: &str,
        sha: &str,
        at: i64,
    ) -> Result<Value> {
        let rows = self.reap(db, at)?;
        let preview = self
            .previews
            .get_mut(id)
            .filter(|p| {
                p.artifact == artifact
                    && rows.iter().any(|r| {
                        r["id"] == id && r["status"] == "completed" && r["result"] == p.receipt
                    })
            })
            .ok_or_else(|| reject(404, "No available concept preview for that response"))?;
        if self.files.read_preview(&preview.file).is_err() {
            return Err(reject(404, "Private concept preview is unavailable"));
        }
        if preview.file.sha() != sha {
            return Err(reject(409, "Approval does not match the reviewed concept"));
        }
        preview.approved = true;
        Ok(json!({"artifactId":artifact,"sha256":sha,"status":"owner-approved-2d"}))
    }
}
