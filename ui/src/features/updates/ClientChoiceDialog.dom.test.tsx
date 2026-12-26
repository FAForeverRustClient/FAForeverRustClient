// @vitest-environment happy-dom

import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { en } from "../../i18n/catalog/en";
import type { ClientChoice } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { failOnConsoleError } from "../../testing/consoleGuard";
import { ClientChoiceDialog } from "./ClientChoiceDialog";

failOnConsoleError();

const open = (choice: Partial<ClientChoice>) => {
  const asked = vi.spyOn(native, "clientChoice")
    .mockResolvedValue({ available: true, chosen: null, nativeFailed: false, ...choice });
  render(<ClientChoiceDialog />);
  return asked;
};
const button = (key: "clientChoice.native" | "clientChoice.classic") =>
  screen.findByRole("button", { name: en[key] });

describe("the choice between the two clients", () => {
  beforeEach(() => vi.restoreAllMocks());

  it.each([{ available: false }, { chosen: "classic" as const }])("is not asked with %o", async (choice) => {
    const asked = open(choice);
    await waitFor(() => expect(asked).toHaveBeenCalled());
    await asked.mock.results[0].value;
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("puts the native client first and cannot be waved away", async () => {
    open({});
    expect((await button("clientChoice.native")).className).toContain("btn-primary");
    expect((await button("clientChoice.classic")).className).not.toContain("btn-primary");
    expect(screen.getByText(en["clientChoice.switchLater"])).toBeTruthy();
    await userEvent.keyboard("{Escape}");
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.queryByText(en["clientChoice.nativeFailed"])).toBeNull();
  });

  it("closes for the classic client", async () => {
    const chosen = vi.spyOn(native, "chooseClient").mockResolvedValue();
    open({});
    await userEvent.click(await button("clientChoice.classic"));
    expect(chosen).toHaveBeenCalledExactlyOnceWith("classic");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("says why the native client could not be used, and asks again", async () => {
    vi.spyOn(native, "chooseClient").mockRejectedValue("A game is running.");
    open({ nativeFailed: true });
    await userEvent.click(await button("clientChoice.native"));
    expect(await screen.findByText(en["clientChoice.nativeFailed"])).toBeTruthy();
    await waitFor(async () => expect((await button("clientChoice.native")).hasAttribute("disabled")).toBe(false));
  });
});
