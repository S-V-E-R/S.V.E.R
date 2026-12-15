-- Provider sign-in from the mobile app (docs/MOBILE.md): the callback hands the app a one-time code
-- for sver://auth, which only the app that started the sign-in can exchange (it holds the verifier).
ALTER TABLE oauth_states DROP CONSTRAINT oauth_states_intent_check;
ALTER TABLE oauth_states ADD CONSTRAINT oauth_states_intent_check CHECK (intent IN ('login', 'signup', 'link', 'reauth', 'chat', 'app'));
CREATE TABLE oauth_app_codes (
    code_hash text PRIMARY KEY,
    challenge text NOT NULL,
    user_id text NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    auth_version bigint NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '2 minutes'
);
