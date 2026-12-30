# Chat game example

Viewers type `!play` in chat to join, the streamer types `!start`, and the game posts the winner. It shows the parts any chat game needs: sign-in, the chat socket, telling players apart and posting back. The guide is at [sver.tv/developers](https://sver.tv/developers#chat-games).

1. Register an app in Settings → Developer on sver.tv and copy its client ID.
2. With Node 22 or newer: `node chat-game.mjs YOUR_CLIENT_ID`
3. Open the link it prints, signed in as the streamer, and approve the code.

The sign-in stays in `chat-game.tokens.json`, in the folder you run it from. Delete it, or remove the app under Settings → Connected apps, to sign out.

Players are kept by their permanent ID (`author.id`), so a rename doesn't lose their wins or hand them to someone else. If the streamer has linked their Twitch, YouTube or Kick chat, people there can type `!play` too. They have no S.V.E.R account, so they are kept by platform and that platform's ID (`outside.platform` and `outside.sender_id`). Someone who joins from two platforms counts as two players. If your game already reads one of those chats itself, skip its lines here, or its players join twice. The game's own messages show only in S.V.E.R chat.

S.V.E.R doesn't filter names from other platforms, so the game takes links and mentions out of them before it posts one. It has no banned-word list; add one if you need it. YouTube lets apps keep its data for at most 30 days without refreshing it, so if you save players, delete a YouTube player's ID and name once they haven't played for 30 days. Wins last until the game stops; a real game would save them.

The game posts as the streamer, and chat commands work from the first word. So start every line with your own text, never with a player's name: someone could be called `!giveaway end`.

`node chat-game/test.mjs` (from `integrations/`) tests it against a fake S.V.E.R. It has not run in a live channel yet.
