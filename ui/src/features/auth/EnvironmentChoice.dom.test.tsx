// @vitest-environment happy-dom
//
// The FAF deployment on the sign-in screen (issue 863): folded away for
// players, open and named while the client is on another one, and a choice
// goes to the shell, which restarts or says why not.

import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { en } from "../../i18n/catalog/en";
import type { FafEnvironment } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { useAppStore } from "../../store/store";
import { failOnConsoleError } from "../../testing/consoleGuard";
import { applyEvent } from "../../testing/mounted";
import { EnvironmentChoice } from "./EnvironmentChoice";

vi.mock("../../ipc/client");

failOnConsoleError();

const runOn = (environment: FafEnvironment) =>
  applyEvent({ kind: "Session", event: { ...useAppStore.getState().state.session, environment } });

const fold = () => screen.getByText(en["auth.developers"]).closest("details");

const pick = async (name: string) => {
  const user = userEvent.setup();
  await user.click(screen.getByRole("combobox", { name: en["auth.environment"] }));
  await user.click(screen.getByRole("option", { name }));
};

describe("the FAF environment on the sign-in screen", () => {
  beforeEach(() => vi.restoreAllMocks());

  it("is folded away on the live servers and open on any other", () => {
    render(<EnvironmentChoice disabled={false} />);
    runOn("production");
    expect(fold()?.open).toBe(false);
    runOn("test");
    expect(fold()?.open).toBe(true);
  });

  it("switches to the one picked, and not to the one in use", async () => {
    const switched = vi.spyOn(native, "switchEnvironment").mockResolvedValue();
    render(<EnvironmentChoice disabled={false} />);
    runOn("test");
    await pick(en["auth.environment.test"]);
    expect(switched).not.toHaveBeenCalled();
    await pick(en["auth.environment.local"]);
    expect(switched).toHaveBeenCalledExactlyOnceWith("local");
  });

  it("says why it could not switch", async () => {
    vi.spyOn(native, "switchEnvironment").mockRejectedValue("A game is running.");
    render(<EnvironmentChoice disabled={false} />);
    runOn("test");
    await pick(en["auth.environment.production"]);
    expect((await screen.findByRole("alert")).textContent).toContain("A game is running.");
  });
});
