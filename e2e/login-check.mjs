// Sign two players in to the local stack at once, and have the lobby server
// answer each: `node e2e/login-check.mjs`. This speaks the lobby protocol
// itself; it does not run the client.
import { accessToken, LOBBY_URL } from "./stack.mjs";

// From FAF's test data. Player 3 is banned there.
const PLAYERS = [{ id: 1, name: "test" }, { id: 2, name: "Dostya" }];
const TIMEOUT_MS = 40_000;

function signIn({ id, name }) {
  return new Promise((resolve, reject) => {
    const seen = new Set();
    const socket = new WebSocket(LOBBY_URL);
    let asking;
    const finish = (settle, value) => {
      clearTimeout(timeout);
      clearInterval(asking);
      socket.close();
      settle(value);
    };
    const fail = (reason) =>
      finish(reject, new Error(`${name}: ${reason}. Received: ${[...seen].join(", ") || "nothing"}`));
    const timeout = setTimeout(() => fail("timed out"), TIMEOUT_MS);
    const send = (message) => socket.send(`${JSON.stringify(message)}\n`);

    socket.onerror = () => fail("could not connect");
    socket.onclose = () => fail("the connection was closed");
    socket.onopen = () => send({ command: "ask_session", user_agent: "faf-rust-client", version: "0.0.0" });
    socket.onmessage = ({ data }) => {
      for (const line of String(data).split("\n").filter((text) => text.trim())) {
        const message = JSON.parse(line);
        seen.add(message.command);
        if (message.command === "session") {
          send({ command: "auth", token: accessToken(id), unique_id: "e2e", session: message.session });
        } else if (message.command === "welcome") {
          const me = message.me?.login ?? message.login;
          if (me !== name) return fail(`signed in as ${me}`);
          // The lobby server picks the session up on its own time: ask again until it answers.
          asking ??= setInterval(() => send({ command: "matchmaker_info" }), 1000);
        } else if (message.command === "matchmaker_info" && seen.has("welcome")) {
          const queues = message.queues.map((queue) => queue.queue_name);
          return finish(resolve, `${name}: signed in, matchmaker queues ${queues.join(", ")}`);
        } else if (/^(authentication_fail|failed_message)/.test(message.command)) {
          return fail(line);
        }
      }
    };
  });
}

const results = await Promise.allSettled(PLAYERS.map(signIn));
for (const { status, value, reason } of results) {
  if (status === "fulfilled") {
    console.log(value);
  } else {
    console.error(reason.message);
    process.exitCode = 1;
  }
}
