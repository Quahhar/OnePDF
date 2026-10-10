-- A thumbnail is an object in the blob store, like the file it shows, and the
-- row keeps only its key.
--
-- The owner, 2026-10-08: "Don't store files in database and anything that
-- don't need to be stored in the database". A thumbnail is a picture, kept
-- here sealed with the master key since 0001. Its sealed bytes now go to the
-- bucket, unchanged, under a key of the same shape as a file's.
--
-- `thumbnail` stays for now, and is read while it holds anything:
-- `onepdf-server move-to-s3` moves each one and empties the column, and a
-- later migration drops it. Dropping it here would drop the thumbnails, since
-- migrations run before anything can move them.

ALTER TABLE files ADD COLUMN thumbnail_key TEXT;
