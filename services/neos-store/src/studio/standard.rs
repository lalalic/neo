//! Standard Responses handoff for an authenticated Studio selection.
use super::{identifier, reject, style::Style, Preview, Result, Source, Studio};
use crate::{
    api,
    studio_files::{PREVIEW_TTL, SOURCE_TTL},
    worker::new_id,
};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const PREPARE_TTL: i64 = 45_000;
const REFERENCE_PROVIDER: &str = "openai-imagegen";

pub(super) fn valid_request_key(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

/// The caller owns creative instructions; core only appends the verified
/// reference/output contract. Named styles are accepted only for old clients.
pub(super) struct ClientPrompt {
    instructions: String,
    fingerprint: String,
    legacy_default: bool,
}
impl ClientPrompt {
    pub(super) fn from_request(body: &Value) -> Result<Self> {
        if let Some(input) = body.get("instructions") {
            if body.get("visualStyle").is_some() || body.get("customStyle").is_some() {
                return Err(reject(422, "Use one creative input format"));
            }
            let instructions = input
                .as_str()
                .map(str::trim)
                .filter(|x| {
                    !x.is_empty()
                        && x.len() <= 8_000
                        && !x
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                })
                .ok_or_else(|| reject(422, "Invalid client instructions"))?;
            return Ok(Self {
                instructions: instructions.into(),
                fingerprint: format!("{:x}", Sha256::digest(instructions.as_bytes())),
                legacy_default: false,
            });
        }
        let style = Style::from_request(body)?;
        Ok(Self {
            instructions: format!(
                concat!(
                    "Create one full-body 2D Q-style Sprite, with a big head and a short body ",
                    "roughly three heads tall. Keep the person recognizable: preserve their ",
                    "apparent age, face shape, complexion, hair, glasses, facial hair and ",
                    "memorable features when present. Frame head to shoes with no text, logos ",
                    "or extra people. Visual treatment: {}"
                ),
                style.direction()
            ),
            fingerprint: style.fingerprint(),
            legacy_default: style.is_default(),
        })
    }
}

pub(super) struct Prepared {
    pub(super) source: Source,
    input: String,
    request_key: Option<String>,
    style_fingerprint: String,
    at: i64,
}

impl Studio {
    pub(super) fn prepare(
        &mut self,
        db: &mut Connection,
        png: &[u8],
        request_key: Option<&str>,
        prompt: ClientPrompt,
        at: i64,
    ) -> Result<Value> {
        self.reap(db, at)?;
        let style_fingerprint = prompt.fingerprint;
        if let Some(request_key) = request_key {
            let digest = format!("{:x}", Sha256::digest(png));
            if let Some((key, draft)) = self
                .prepared
                .iter()
                .find(|(_, d)| d.request_key.as_deref() == Some(request_key))
            {
                if draft.source.file.sha() != digest || draft.style_fingerprint != style_fingerprint
                {
                    return Err(reject(
                        409,
                        "Generate request already belongs to another photo or style",
                    ));
                }
                return Ok(json!({"key":key,"input":draft.input}));
            }
            let saved = db.query_row::<String, _, _>(
                "SELECT payload FROM api_responses WHERE json_extract(payload,'$.referenceAuthorization.requestKey')=?1",
                [request_key], |row|row.get(0),
            ).optional()?;
            if let Some(saved) = saved {
                let response: Value = serde_json::from_str(&saved)?;
                let reference = &response["referenceAuthorization"];
                let same_style = reference["styleFingerprint"]
                    .as_str()
                    .map_or_else(|| prompt.legacy_default, |saved| saved == style_fingerprint);
                if reference["sha256"] != digest || !same_style {
                    return Err(reject(
                        409,
                        "Generate request already belongs to another photo or style",
                    ));
                }
                return Ok(json!({"key":response["key"],"input":response["input"]}));
            }
        }
        let key = format!("studio_{}", new_id()?);
        let file = self.selected_photo(png)?;
        let output = self.files.output_path(&file)?;
        let input = format!(
            concat!(
                "{} ",
                "Read the absolute photo path {} with Neo Core content (image/png). ",
                "Use only that exact typed image as the reference for OpenAI ImageGen. ",
                "Save one PNG to {}. Return only JSON with output_path, mime_type, ",
                "width, height, and sha256. Do not make 3D or replace Sprite."
            ),
            prompt.instructions,
            serde_json::to_string(file.path())?,
            serde_json::to_string(&output)?
        );
        self.prepared.insert(
            key.clone(),
            Prepared {
                source: Source {
                    file,
                    expires: at.saturating_add(PREPARE_TTL),
                },
                input: input.clone(),
                request_key: request_key.map(str::to_owned),
                style_fingerprint,
                at,
            },
        );
        Ok(json!({"key":key,"input":input}))
    }

    /// Called for the regular Responses path. The only way to add a scoped
    /// reference is a current server-minted key produced by signed Generate.
    pub(crate) fn model(
        &mut self,
        db: &mut Connection,
        args: &Value,
        at: i64,
    ) -> Result<(u16, Value)> {
        self.reap(db, at)?;
        let key = args["key"].as_str().unwrap_or_default();
        let draft = if args["action"] == "create" {
            self.prepared.get(key)
        } else {
            None
        };
        let Some(draft) = draft else {
            return api::model_request(db, args, at);
        };
        let body = &args["body"];
        if body != &json!({"model":"neo/dots","input":draft.input,"stream":false}) {
            return Err(reject(
                409,
                "Responses input does not match the selected Studio photo",
            ));
        }
        self.files.validated_source(&draft.source.file)?;
        let expiry = at.saturating_add(SOURCE_TTL);
        let grant = json!({
            "action":"openai-concept-generate-v1","provider":REFERENCE_PROVIDER,
            "sourcePath":draft.source.file.path(),"sha256":draft.source.file.sha(),
            "mimeType":"image/png","size":draft.source.file.size(),
            "outputPath":self.files.output_path(&draft.source.file)?,
            "recordedAt":draft.at,"expiresAt":expiry,
            "requestKey":draft.request_key,"styleFingerprint":draft.style_fingerprint
        });
        let result = api::model_request_with_reference(db, args, at, Some(grant))?;
        if result.0 == 202 {
            let id = result.1["id"]
                .as_str()
                .ok_or_else(|| reject(409, "No Responses identity"))?;
            let mut source = self.prepared.remove(key).expect("matched draft").source;
            source.expires = expiry;
            self.sources.insert(id.into(), source);
        }
        Ok(result)
    }

    pub(super) fn materialize_standard(&mut self, id: &str, row: &Value, at: i64) -> Result<()> {
        let source = self
            .sources
            .get(id)
            .ok_or_else(|| reject(404, "Sprite concept expired"))?;
        let output = self.files.output_path(&source.file)?;
        let raw = row["result"]
            .as_str()
            .ok_or_else(|| reject(422, "Expected one PNG report"))?;
        let result: Value =
            serde_json::from_str(raw).map_err(|_| reject(422, "Expected one PNG report"))?;
        if result.as_object().map_or(0, |v| v.len()) != 5
            || result["output_path"].as_str() != output.to_str()
            || result["mime_type"] != "image/png"
            || !result["width"].as_u64().is_some_and(|n| n > 0)
            || !result["height"].as_u64().is_some_and(|n| n > 0)
            || !identifier(&result["sha256"], "", 64)
        {
            return Err(reject(422, "Report does not match the assigned PNG"));
        }
        let file = self.files.stage_output(&source.file)?;
        let bytes = self.files.read_preview(&file)?;
        let width = u32::from_be_bytes(bytes[16..20].try_into().expect("validated PNG header"));
        let height = u32::from_be_bytes(bytes[20..24].try_into().expect("validated PNG header"));
        if Some(u64::from(width)) != result["width"].as_u64()
            || Some(u64::from(height)) != result["height"].as_u64()
            || Some(file.sha()) != result["sha256"].as_str()
        {
            self.files.remove_preview(&file)?;
            return Err(reject(422, "Report does not match the generated PNG"));
        }
        self.previews.insert(
            id.into(),
            Preview {
                file,
                expires: at.saturating_add(PREVIEW_TTL),
                artifact: format!("spv_{}", new_id()?),
                lease: Value::Null,
                receipt: raw.into(),
                approved: false,
            },
        );
        Ok(())
    }
}
