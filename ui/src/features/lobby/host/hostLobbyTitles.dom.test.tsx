// @vitest-environment happy-dom

import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LOCALE_KEYS, t } from "../../../i18n";
import { resetLocaleForTests } from "../../../i18n/store";
import { seedStore, sentCommands } from "../../../testing/mounted";
import { HostCoopModal } from "./HostCoopModal";
import { HostGameModal } from "./HostGameModal";

vi.mock("../../../ipc/client");

const map = { folderName: "scmp_009", displayName: "Isis", maxPlayers: 4, width: 512, height: 512 };

function mountCustom(name: string) {
  seedStore((state) => ({
    ...state,
    auth: { ...state.auth, status: "loggedIn", player: { id: 7, name, roles: [] } },
    maps: { ...state.maps, installed: [map] },
  }));
  render(<HostGameModal initialMap={map.folderName} onClose={vi.fn()} />);
}

function mountCoop(name: string) {
  seedStore((state) => ({
    ...state,
    coop: {
      ...state.coop,
      missions: [{
        id: 1,
        name,
        description: "",
        version: 1,
        downloadUrl: "",
        thumbnailUrlSmall: "",
        thumbnailUrlLarge: "",
        mapFolderName: "scca_coop_a01.v0001",
        scenarioId: null,
        order: 1,
      }],
    },
  }));
  render(<HostCoopModal onClose={vi.fn()} />);
}

function submitSuggestedTitle() {
  const field = screen.getByRole<HTMLInputElement>("textbox", { name: t("lobby.host.gameTitle") });
  expect(field.value).toMatch(/^[ -~]{1,64}$/);

  const submit = screen.getByRole<HTMLButtonElement>("button", { name: t("lobby.host.submit") });
  expect(submit.disabled).toBe(false);
  fireEvent.click(submit);
  const submittedTitles = sentCommands().flatMap(({ kind, command }) =>
    kind === "Lobby" && command.type === "host" ? [command.payload.config.title] : [],
  );
  expect(submittedTitles).toEqual([field.value]);
  return field.value;
}

describe("default lobby titles", () => {
  afterEach(() => resetLocaleForTests());

  it.each(LOCALE_KEYS)("can host a custom game without editing the title in %s", (locale) => {
    resetLocaleForTests(locale);
    mountCustom("PlayerOne");
    expect(submitSuggestedTitle()).toContain("PlayerOne");
  });

  it.each(LOCALE_KEYS)("can host a co-op mission without editing the title in %s", (locale) => {
    resetLocaleForTests(locale);
    mountCoop("Operation Ivy");
    expect(submitSuggestedTitle()).toContain("Operation Ivy");
  });

  it("falls back to a valid title for a non-ASCII player name", () => {
    resetLocaleForTests("ru");
    mountCustom("Игрок");
    expect(submitSuggestedTitle()).toBe("Custom game");
  });

  it("falls back to a valid title for a non-ASCII mission name", () => {
    resetLocaleForTests("fr");
    mountCoop("Opération");
    expect(submitSuggestedTitle()).toBe("Co-op mission");
  });
});
