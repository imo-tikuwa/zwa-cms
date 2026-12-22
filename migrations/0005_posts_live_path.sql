-- The post's URL on the site as of the last publish (NULL when it wasn't
-- on the site). Saving a post that is live under another URL offers a
-- redirect from this one. Set by the publish step, not by saving.
ALTER TABLE posts ADD COLUMN live_path TEXT;
