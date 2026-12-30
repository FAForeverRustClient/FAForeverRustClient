// @vitest-environment happy-dom
//
// "Edit topic" in the chat header: for a channel's operators alone, as in the
// Java client, and it can take the topic away, which `/topic` cannot.

import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ChatChannel, ChatStatus } from "../../ipc/bindings";
import { failOnConsoleError } from "../../testing/consoleGuard";
import { clearSentCommands, seedStore, sentCommands } from "../../testing/mounted";
import { ChatView } from "./ChatView";

vi.mock("../../ipc/client");

failOnConsoleError();

interface ChatOptions {
  name?: string;
  status?: ChatStatus;
}

function openChat(elevation: string, { name = "#aeolus", status = "connected" }: ChatOptions = {}) {
  const channel: ChatChannel = {
    name,
    topic: "Welcome to FAF",
    messages: [],
    users: [{ name: "Me", elevation }, { name: "QAI", elevation: "@" }],
    unread: 0,
    unreadMentions: 0,
  };
  seedStore((state) => ({
    ...state,
    chat: { ...state.chat, status, username: "Me", activeChannel: name, channels: [channel] },
  }));
  render(<ChatView />);
  clearSentCommands();
}

const editButton = () => screen.queryByRole("button", { name: "Edit topic" });
const topicSent = (topic: string) => [
  { kind: "Chat", command: { type: "setTopic", payload: { channel: "#aeolus", topic } } },
];

async function openEditor() {
  const user = userEvent.setup();
  openChat("@");
  await user.click(editButton()!);
  return { user, field: screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Topic of #aeolus" }) };
}

describe("editing a channel's topic", () => {
  it("is offered to an operator of a connected channel and nobody else", () => {
    openChat("@");
    expect(editButton()).toBeTruthy();
  });

  it.each([
    ["a member", "", {}],
    ["a voiced member", "+", {}],
    ["an operator without a connection", "@", { status: "disconnected" }],
    ["a private conversation", "@", { name: "QAI" }],
  ] as Array<[string, string, ChatOptions]>)(
    "is not offered to %s",
    (_, elevation, options) => {
      openChat(elevation, options);
      expect(editButton()).toBeNull();
    },
  );

  it("starts from the topic as it is and saves on Enter", async () => {
    const { user, field } = await openEditor();
    expect(field.value).toBe("Welcome to FAF");
    await user.clear(field);
    await user.type(field, "Cup tonight{Enter}");
    expect(sentCommands()).toEqual(topicSent("Cup tonight"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("takes the topic away when the field is emptied", async () => {
    const { user, field } = await openEditor();
    await user.clear(field);
    await user.click(screen.getByRole("button", { name: "Save topic" }));
    expect(sentCommands()).toEqual(topicSent(""));
  });

  it("does not send a topic over the limit", async () => {
    const { user, field } = await openEditor();
    await user.clear(field);
    await user.click(field);
    await user.paste("x".repeat(351));
    expect(screen.getByText("351 / 350")).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Save topic" }).disabled).toBe(true);
    await user.keyboard("{Enter}");
    expect(sentCommands()).toEqual([]);
  });
});
