-- What the last publish put on the site: one row, a JSON object
-- {published_at, files: {path: hash}, worker}. The publish plan compares a
-- new build with it to list the pages and files that would change.
CREATE TABLE published_files (
  id         INTEGER PRIMARY KEY CHECK (id = 1),
  manifest   TEXT NOT NULL,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
