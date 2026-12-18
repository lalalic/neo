PRAGMA foreign_keys=ON;
PRAGMA application_id=1313165140;
PRAGMA user_version=1;

CREATE TABLE migration (
  id INTEGER PRIMARY KEY CHECK(id=1),
  legacy_version INTEGER NOT NULL CHECK(legacy_version=2),
  source_sha256 TEXT NOT NULL CHECK(length(source_sha256)=64),
  root_fields TEXT NOT NULL CHECK(json_valid(root_fields)),
  had_api_responses INTEGER NOT NULL CHECK(had_api_responses IN (0,1))
) STRICT;
CREATE TABLE seats (
  seat_id TEXT PRIMARY KEY NOT NULL,
  ordinal INTEGER NOT NULL UNIQUE,
  source TEXT NOT NULL,
  slot INTEGER CHECK(slot IS NULL OR slot>0),
  generation INTEGER CHECK(generation IS NULL OR generation>0),
  state TEXT NOT NULL,
  mode TEXT CHECK(mode IS NULL OR mode IN ('chat','api')),
  run_id TEXT,
  array_flags INTEGER NOT NULL CHECK(array_flags BETWEEN 0 AND 15),
  payload TEXT NOT NULL CHECK(json_valid(payload))
) STRICT;
CREATE INDEX seats_roster ON seats(source,slot,generation);
CREATE TABLE messages (
  seat_id TEXT NOT NULL REFERENCES seats(seat_id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  id TEXT NOT NULL,
  payload TEXT NOT NULL CHECK(json_valid(payload)),
  PRIMARY KEY (seat_id,ordinal), UNIQUE(seat_id,id)
) STRICT, WITHOUT ROWID;
CREATE TABLE questions (
  seat_id TEXT NOT NULL REFERENCES seats(seat_id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  id TEXT NOT NULL,
  payload TEXT NOT NULL CHECK(json_valid(payload)),
  PRIMARY KEY (seat_id,ordinal), UNIQUE(seat_id,id)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX questions_request ON questions(seat_id,json_extract(payload,'$.requestId'));
CREATE TABLE directions (
  seat_id TEXT NOT NULL REFERENCES seats(seat_id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  id TEXT NOT NULL,
  payload TEXT NOT NULL CHECK(json_valid(payload)),
  PRIMARY KEY (seat_id,ordinal), UNIQUE(seat_id,id)
) STRICT, WITHOUT ROWID;
CREATE TABLE reports (
  seat_id TEXT NOT NULL REFERENCES seats(seat_id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  id TEXT NOT NULL,
  payload TEXT NOT NULL CHECK(json_valid(payload)),
  PRIMARY KEY (seat_id,ordinal), UNIQUE(seat_id,id)
) STRICT, WITHOUT ROWID;
CREATE TABLE api_responses (
  id TEXT PRIMARY KEY NOT NULL,
  ordinal INTEGER NOT NULL UNIQUE,
  status TEXT NOT NULL,
  view_seat_id TEXT,
  payload TEXT NOT NULL CHECK(json_valid(payload))
) STRICT;
CREATE INDEX api_responses_by_seat ON api_responses(view_seat_id,ordinal DESC);
