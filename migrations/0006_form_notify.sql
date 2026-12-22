-- Where a form's submissions are announced: JSON array of
-- {id, kind: discord|slack|webhook, url, enabled, exclude: [field id],
--  headers?: [{name, value}], body?: template}. Read by the site's Worker.
ALTER TABLE forms ADD COLUMN notify TEXT NOT NULL DEFAULT '[]';

-- Set by the Worker when a notification could not be sent.
ALTER TABLE form_submissions ADD COLUMN notify_error TEXT;
