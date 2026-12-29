import { ConfirmDialog } from "../../design-system/ConfirmDialog";
import { useEffect, useRef, useState } from "react";
import { Button } from "../../design-system/Button";
import { Icon } from "../../design-system/Icon";
import { NumberInput } from "../../design-system/NumberInput";
import { ipc } from "../../ipc/client";
import { native } from "../../ipc/native";
import { useAppStore } from "../../store/store";
import { formatBytes } from "../../shared/format/formatBytes";
import { formatDate } from "../../shared/format/dates";
import { useTranslation } from "../../i18n/useTranslation";
import { SettingRow, SettingsGroup, SettingsSwitch, useSettingsIndexEntry } from "./SettingControls";
import type { GamePreferencesPatch } from "../../ipc/bindings";
import { cachedVersionRelease, cachedVersionReleaseId } from "./cachedVersionRelease";

/// Mirrors `faf_domain::state::settings::MAX_KEPT_GENERATED_MAPS`, so the
/// input never offers a number the backend would quietly clamp.
const MAX_KEPT_GENERATED_MAPS = 500;

const save = (patch: GamePreferencesPatch) =>
  ipc.send({ kind: "Settings", command: { type: "patchGame", payload: { patch } } });

export function GameCacheSettingsSection() {
  const { t } = useTranslation();
  useSettingsIndexEntry(
    t("settings.game.knownVersions"), t("settings.game.knownVersionsHint"),
    t("settings.storage.protect"), t("settings.storage.release"), t("settings.storage.managed"),
    t("settings.storage.temporary"), t("settings.storage.clearAll"),
    t("settings.game.openCacheFolder"), t("settings.game.refreshCache"),
  );
  const preferences = useAppStore((state) => state.state.settings.game);
  const cacheInfo = useAppStore((state) => state.state.settings.cacheInfo);
  const releases = useAppStore((state) => state.state.changelog.releases);
  const releaseStatus = useAppStore((state) => state.state.changelog.status.type);
  const requestedDates = useRef(false);

  // Reuse one index for every cached version, including when another reader
  // already requested it. Missing/unverified dates do not cause retry loops.
  useEffect(() => {
    const numbered = cacheInfo?.versions.map(cachedVersionReleaseId).filter(id => id !== null) ?? [];
    if (numbered.length === 0) return;
    if (releaseStatus === "loading") { requestedDates.current = true; return; }
    if (requestedDates.current || numbered.every(id => releases.some(release => release.id === id))) return;
    requestedDates.current = true;
    void ipc.send({ kind: "Changelog", command: { type: "load" } });
  }, [cacheInfo?.versions, releases, releaseStatus]);

  const setKeepGeneratedMaps = (keepGeneratedMaps: boolean) => {
    void save({ keepGeneratedMaps });
  };

  const setKeepGeneratedMapsLimit = (keepGeneratedMapsLimit: number) => {
    void save({
      keepGeneratedMapsLimit: Math.max(0, Math.min(MAX_KEPT_GENERATED_MAPS, keepGeneratedMapsLimit)),
    });
  };

  const setCacheLifetime = (days: number) => {
    void save({
      cacheLifetimeDays: days === 0 ? null : days,
    });
  };

  const setCacheSizeAlert = (gb: number) => {
    void save({
      cacheSizeAlertGb: gb === 0 ? null : gb,
    });
  };

  const handleRefreshCache = () => {
    requestedDates.current = false;
    void ipc.send({ kind: "Settings", command: { type: "refreshGameCache" } });
  };

  const [removal, setRemoval] = useState<"all" | { name: string; version: number } | null>(null);
  const confirmRemoval = () => {
    if (!removal) return;
    void ipc.send({ kind: "Settings", command: removal === "all"
      ? { type: "clearGameCache" }
      : { type: "removeGameVersion", payload: removal } });
    setRemoval(null);
  };

  const openVersionUrl = (url: string | null) => {
    if (url) {
      void native.openUrl(url);
    }
  };

  const handleOpenCacheFolder = () => {
    void native.openClientFolder("gameCache");
  };

  const currentLifetime = preferences.cacheLifetimeDays ?? 0;
  const currentAlertGb = preferences.cacheSizeAlertGb ?? 0;

  return (
    <>
      <SettingsGroup>
        {/* Keeping generated maps is a retention question about files on disk, so
            it is filed with the rest of the disk the client spends rather than
            beside the switch that generates them. Same slice of settings either
            way: only the register it is drawn in has changed. */}
        <SettingRow label={t("settings.game.keepGeneratedMaps")} hint={t("settings.game.keepGeneratedMapsLimitHint")}>
          <div className="settings-inline-pair">
            <SettingsSwitch
              checked={preferences.keepGeneratedMaps ?? false}
              onChange={setKeepGeneratedMaps}
              label={t("settings.game.keepGeneratedMaps")}
            />
            {/* How many, next to whether. Keeping everything is what filled a
                system drive in the thread that asked for this, and keeping
                nothing is already the switch beside it; zero means no limit
                because that is the old behaviour and it stays reachable. */}
            <NumberInput
              className="number-input"
              value={preferences.keepGeneratedMapsLimit ?? 0}
              min={0}
              max={MAX_KEPT_GENERATED_MAPS}
              disabled={!(preferences.keepGeneratedMaps ?? false)}
              aria-label={t("settings.game.keepGeneratedMapsLimit")}
              onChange={setKeepGeneratedMapsLimit}
            />
          </div>
        </SettingRow>
        <SettingRow label={t("settings.game.cacheLifetime")}>
          <select
            className="settings-select"
            value={currentLifetime}
            onChange={(event) => setCacheLifetime(Number(event.target.value))}
            aria-label={t("settings.game.cacheLifetime")}
          >
            <option value={30}>{t("settings.game.cacheLifetime.default")}</option>
            <option value={14}>{t("settings.game.cacheLifetime.days", { days: "14" })}</option>
            <option value={60}>{t("settings.game.cacheLifetime.days", { days: "60" })}</option>
            <option value={90}>{t("settings.game.cacheLifetime.days", { days: "90" })}</option>
            <option value={0}>{t("settings.game.cacheLifetime.disabled")}</option>
          </select>
        </SettingRow>

        <SettingRow
          label={t("settings.game.cacheSizeAlert")}
          hint={t("settings.game.cacheSizeAlertHint")}
        >
          <select
            className="settings-select"
            value={currentAlertGb}
            onChange={(event) => setCacheSizeAlert(Number(event.target.value))}
            aria-label={t("settings.game.cacheSizeAlert")}
          >
            <option value={10}>{t("settings.game.cacheSizeAlert.default")}</option>
            <option value={5}>{t("settings.game.cacheSizeAlert.gb", { gb: "5" })}</option>
            <option value={15}>{t("settings.game.cacheSizeAlert.gb", { gb: "15" })}</option>
            <option value={20}>{t("settings.game.cacheSizeAlert.gb", { gb: "20" })}</option>
            <option value={30}>{t("settings.game.cacheSizeAlert.gb", { gb: "30" })}</option>
            <option value={0}>{t("settings.game.cacheSizeAlert.disabled")}</option>
          </select>
        </SettingRow>

        <SettingRow
          label={t("settings.game.cacheRollingBranches")}
          badge={<span className="setting-experimental-badge">{t("settings.game.experimentalBadge")}</span>}
          hint={t("settings.game.cacheRollingBranchesHint")}
        >
          <SettingsSwitch
            checked={preferences.cacheRollingBranches ?? false}
            onChange={(cacheRollingBranches) => void save({ cacheRollingBranches })}
            label={t("settings.game.cacheRollingBranches")}
          />
        </SettingRow>
      </SettingsGroup>

      {/* What is on disk now, and the builds it holds. The total is the row's
          label and its three actions sit where every row keeps its control. */}
      <SettingsGroup title={t("settings.game.cacheStorage")}>
        <SettingRow
          label={t("settings.game.cacheUsed", { size: formatBytes(cacheInfo?.totalSizeBytes ?? 0) })}
          detail={t("settings.game.cacheContents", { count: cacheInfo?.totalFiles ?? 0 })}
        >
          <Button onClick={handleOpenCacheFolder}>{t("settings.game.openCacheFolder")}</Button>
          <Button onClick={handleRefreshCache}>{t("settings.game.refreshCache")}</Button>
        </SettingRow>

        <div className="setting-block">
          <span className="setting-label">{t("settings.game.knownVersions")}</span>
          <span className="setting-hint">{t("settings.game.knownVersionsHint")}</span>
          {cacheInfo?.versions && cacheInfo.versions.length > 0 ? (
            <ul className="settings-cache-versions">
              {cacheInfo.versions.map((ver) => {
                const release = cachedVersionRelease(ver, releases);
                const releaseInfo = release.kind === "dated"
                  ? t("settings.game.cachedVersionReleased", { date: formatDate(release.date, "", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" }) })
                  : t(release.kind === "development" ? "settings.game.cachedVersionDevelopment" : "settings.game.cachedVersionDateUnknown");
                const protectLabel = t(ver.protected ? "settings.storage.release" : "settings.storage.protect");
                return (
                  <li key={`${ver.name}:${ver.version}`} className="settings-cache-version">
                    <button
                      type="button"
                      className="settings-cache-version-open"
                      onClick={() => void native.openVersionFolder(ver.name)}
                      title={t("settings.game.openLocalFolder", { name: ver.name })}
                    >
                      <Icon name="folder" size={14} />
                      <span className="settings-cache-version-name">{ver.name}</span>
                      <span className="settings-cache-version-release">{releaseInfo}</span>
                      <span className="settings-cache-version-size">{formatBytes(ver.sizeBytes)}</span>
                    </button>
                    {ver.protected == null ? <span className="muted">{t("settings.storage.unmanaged")}</span> : <>
                      <Button
                        aria-label={`${protectLabel}: ${ver.name}`}
                        onClick={() => void ipc.send({ kind: "Settings", command: { type: "protectGameVersion",
                          payload: { name: ver.name, version: ver.version, protect: !ver.protected } } })}
                      >
                        {protectLabel}
                      </Button>
                      {ver.requiredBy && <span className="muted">{t("settings.storage.requiredBy", { name: ver.requiredBy })}</span>}
                      {!ver.protected && !ver.requiredBy && (
                        <Button
                          aria-label={`${t("settings.game.companions.remove")}: ${ver.name}`}
                          onClick={() => setRemoval({ name: ver.name, version: ver.version })}
                        >
                          {t("settings.game.companions.remove")}
                        </Button>
                      )}
                    </>}
                    {ver.url ? (
                      <button
                        type="button"
                        className="settings-cache-version-link"
                        onClick={() => openVersionUrl(ver.url)}
                        title={t("settings.game.openReleaseNotes", { name: ver.name })}
                        aria-label={t("settings.game.openReleaseNotes", { name: ver.name })}
                      >
                        <Icon name="external" size={14} />
                      </button>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          ) : (
            <span className="muted">{t("settings.game.noCachedVersions")}</span>
          )}
        </div>
        <div className="setting-block">
          <span className="muted">{t("settings.storage.managed")}</span>
          <div className="settings-diagnostic-actions">
            <Button onClick={() => void ipc.send({ kind: "Settings", command: { type: "clearTemporaryGameFiles" } })}>{t("settings.storage.temporary")}</Button>
            <Button
              variant="danger"
              disabled={!cacheInfo || cacheInfo.totalFiles === 0}
              onClick={() => setRemoval("all")}
            >
              {t("settings.storage.clearAll")}
            </Button>
          </div>
        </div>
        {removal && <ConfirmDialog
          title={removal === "all" ? t("settings.storage.clearAll") : removal.name}
          body={t(removal === "all" ? "settings.storage.confirmAll" : "settings.storage.confirmOne")}
          confirmLabel={t(removal === "all" ? "settings.storage.clearAll" : "settings.game.companions.remove")}
          danger
          onCancel={() => setRemoval(null)} onConfirm={confirmRemoval}
        />}
      </SettingsGroup>
    </>
  );
}
