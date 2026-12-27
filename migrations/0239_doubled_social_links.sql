-- Some links imported from the first S.V.E.R hold a full address inside the platform's own, because it was typed
-- into a handle field: https://discord.gg/https://discord.gg/abc. Keep the inner address. Website links are left
-- alone, and so is any link whose inner address is on another site.
UPDATE social_links SET url = regexp_replace(url, '^https://([a-z0-9.-]+)/@?(https://(www\.)?\1/.+)$', '\2')
WHERE platform <> 'website' AND url ~ '^https://([a-z0-9.-]+)/@?(https://(www\.)?\1/.+)$';
