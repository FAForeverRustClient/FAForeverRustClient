// The way into the 3D view from any enlarged map picture. It is there only for
// a map that is on this computer, because it is drawn from the map's files.

import { lazy, Suspense, useEffect, useState } from "react";
import { Button } from "../../design-system/Button";
import { Icon } from "../../design-system/Icon";
import { useTranslation } from "../../i18n/useTranslation";
import { ipc } from "../../ipc/client";
import { useAppStore } from "../../store/store";
import { isOfficialMap } from "../mapPresentation";

const Map3dDialog = lazy(() => import("./Map3dDialog").then((module) => ({ default: module.Map3dDialog })));

/** The folder the map is in, or `null` while it is not installed. */
function useInstalledFolder(folderName: string): string | null {
  const key = folderName.toLocaleLowerCase();
  return useAppStore(({ state: { maps } }) => {
    if (key === "") return null;
    const named = maps.installed.find((map) => map.folderName.toLocaleLowerCase() === key)
      // A game can name a map without its version.
      ?? maps.installed.find((map) => map.folderName.toLocaleLowerCase().startsWith(`${key}.`));
    return named?.folderName ?? (isOfficialMap(folderName) ? folderName : null);
  });
}

export function View3dButton({ folderName, title }: { folderName: string; title: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const folder = useInstalledFolder(folderName);
  const unread = useAppStore(({ state }) => state.maps.installedStatus.type === "idle");
  useEffect(() => {
    if (unread) ipc.send({ kind: "Maps", command: { type: "loadInstalled" } });
  }, [unread]);
  if (folder === null) return null;
  return (
    <>
      <Button
        aria-label={t("maps.view3d.openNamed", { name: title })}
        title={t("maps.view3d.open")}
        onClick={() => setOpen(true)}
      >
        <Icon name="box" size={14} />
        {t("maps.view3d.open")}
      </Button>
      {open && (
        <Suspense fallback={null}>
          <Map3dDialog folderName={folder} title={title} onClose={() => setOpen(false)} />
        </Suspense>
      )}
    </>
  );
}
