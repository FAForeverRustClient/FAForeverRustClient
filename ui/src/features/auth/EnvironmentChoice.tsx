// Which FAF deployment the client talks to: live, FAF's test cluster, or a
// stack on this computer (issue 863). Only offered signed out, since every
// deployment has accounts of its own. The backend fixes it at startup, so a
// choice restarts the client.

import { useState } from "react";
import { Select } from "../../design-system/Select";
import { StatusNotice } from "../../design-system/StatusNotice";
import { useTranslation } from "../../i18n/useTranslation";
import type { FafEnvironment } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { useAppStore } from "../../store/store";

export function EnvironmentChoice({ disabled }: { disabled: boolean }) {
  const { t } = useTranslation();
  const active = useAppStore((s) => s.state.session.environment);
  const [failure, setFailure] = useState<string | null>(null);

  const change = (environment: FafEnvironment) => {
    if (environment === active) return;
    setFailure(null);
    native.switchEnvironment(environment).catch((reason) => setFailure(String(reason)));
  };

  return (
    <details className="login-environment" open={active !== "production" || undefined}>
      <summary>{t("auth.developers")}</summary>
      <div className="login-environment-row">
        <span>{t("auth.environment")}</span>
        <Select
          value={active}
          onChange={change}
          label={t("auth.environment")}
          disabled={disabled}
          placement="top"
          options={[
            { value: "production", label: t("auth.environment.production") },
            { value: "test", label: t("auth.environment.test") },
            { value: "local", label: t("auth.environment.local") },
          ]}
        />
      </div>
      <p>{t("auth.environmentHint")}</p>
      {failure && (
        <StatusNotice tone="error">{t("auth.environmentFailed", { reason: failure })}</StatusNotice>
      )}
    </details>
  );
}
