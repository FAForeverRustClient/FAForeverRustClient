import { useMemo, useState } from "react";
import type { InstalledMod, VaultMod } from "../../ipc/bindings";
import { includesNormalized, isWithinNumberRange } from "../../shared/filterRanges";
import { useRememberedFilters } from "../../shared/filterMemory";
import { isFavoriteMod } from "./favoriteMods";
import { modUpdateAvailable } from "./modVersions";

export type ModTypeFilter = "all" | "ui" | "sim";
export type EnabledFilter = "all" | "enabled" | "disabled";
export type RankedFilter = "all" | "ranked" | "unranked";
export type InstalledModPreset = "all" | "favorites" | "updates";
export type InstalledModSort = "state" | "name" | "rating" | "newest" | "updated" | "author";

/** Where the library's filters are remembered (#447), and where they start. */
const INSTALLED_MOD_FILTERS = "mods.installed";
const NO_INSTALLED_MOD_FILTERS = {
  search: "",
  creator: "",
  preset: "all" as InstalledModPreset,
  modType: "all" as ModTypeFilter,
  enabled: "all" as EnabledFilter,
  ranked: "all" as RankedFilter,
  minimumRating: null as number | null,
  maximumRating: null as number | null,
};

export type InstalledModFilters = ReturnType<typeof useInstalledModFilters>;

export function useInstalledModFilters({
  installed,
  vaultFor,
  favorites,
  favoriteCount,
  updatesCount = 0,
}: {
  installed: InstalledMod[];
  /** The vault's record of an installed mod, by its counterpart: see `modIdentity`. */
  vaultFor: (mod: InstalledMod) => VaultMod | undefined;
  favorites: ReadonlySet<string>;
  /** The starred mods that are installed. */
  favoriteCount: number;
  /** Installed mods that have a newer version in the vault. */
  updatesCount?: number;
}) {
  // The filters, remembered as the setting says (#447). The sort is not one.
  const { filters, setFilter, setFilters } = useRememberedFilters(INSTALLED_MOD_FILTERS, NO_INSTALLED_MOD_FILTERS);
  const { search, creator, modType, enabled, ranked, minimumRating, maximumRating } = filters;
  // Older type and state buttons already stored their values in modType and enabled.
  const preset = (filters.preset === "favorites" && favoriteCount > 0)
    || (filters.preset === "updates" && updatesCount > 0) ? filters.preset : "all";
  const setSearch = (value: string) => setFilter("search", value);
  const setCreator = (value: string) => setFilter("creator", value);
  const choosePreset = (value: InstalledModPreset) => setFilter("preset", value);
  const setModType = (value: ModTypeFilter) => setFilter("modType", value);
  const setEnabled = (value: EnabledFilter) => setFilter("enabled", value);
  const setRanked = (value: RankedFilter) => setFilter("ranked", value);
  const setMinimumRating = (value: number | null) => setFilter("minimumRating", value);
  const setMaximumRating = (value: number | null) => setFilter("maximumRating", value);
  const [sort, setSort] = useState<InstalledModSort>("state");

  const clearSearch = () => setFilters({ ...NO_INSTALLED_MOD_FILTERS, preset });
  const hiddenFilterCount = Number(modType !== "all")
    + Number(enabled !== "all")
    + Number(ranked !== "all")
    + Number(minimumRating !== null || maximumRating !== null);

  const filtered = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    const creatorQuery = creator.trim().toLocaleLowerCase();

    return installed
      .filter((mod) => {
        const meta = vaultFor(mod);
        const isRankedMod = meta?.ranked ?? false;
        const hasUpdate = meta && modUpdateAvailable(mod.version, meta.version);

        // The chip disappears with the last star, so the filter behind it has
        // to as well: otherwise un-starring everything leaves the list empty
        // with no visible filter to explain it.
        if (preset === "favorites" && favoriteCount > 0 && !isFavoriteMod(favorites, mod.uid)) {
          return false;
        }
        if (preset === "updates" && updatesCount > 0 && !hasUpdate) return false;

        if (modType !== "all" && mod.modType !== modType) return false;
        if (enabled !== "all" && mod.enabled !== (enabled === "enabled")) return false;

        if (ranked === "ranked" && !isRankedMod) return false;
        if (ranked === "unranked" && isRankedMod) return false;

        if (creatorQuery) {
          const authorMatch = includesNormalized(mod.author, creatorQuery)
            || (meta && (includesNormalized(meta.author, creatorQuery) || includesNormalized(meta.uploader, creatorQuery)));
          if (!authorMatch) return false;
        }

        if (minimumRating !== null || maximumRating !== null) {
          if (!meta) return false;
          if (!isWithinNumberRange(meta.ratingTenths / 10, minimumRating, maximumRating)) return false;
        }

        if (query) {
          const matches = [
            mod.displayName,
            mod.author,
            mod.description ?? "",
            mod.uid,
            mod.folderName,
            meta?.displayName ?? "",
            meta?.description ?? "",
          ].some((val) => val.toLocaleLowerCase().includes(query));
          if (!matches) return false;
        }

        return true;
      })
      .slice()
      .sort((left, right) => {
        const metaLeft = vaultFor(left);
        const metaRight = vaultFor(right);

        switch (sort) {
          case "state":
            return (
              Number(right.enabled) - Number(left.enabled)
              || left.displayName.localeCompare(right.displayName)
            );
          case "name":
            return left.displayName.localeCompare(right.displayName);
          case "rating":
            return (metaRight?.ratingTenths ?? 0) - (metaLeft?.ratingTenths ?? 0);
          case "newest":
            return (Date.parse(metaRight?.createdAt ?? "") || 0) - (Date.parse(metaLeft?.createdAt ?? "") || 0);
          case "updated":
            // The date the detail panel shows. A mod the vault does not know
            // has none and goes last.
            return (
              (Date.parse(metaRight?.updatedAt || metaRight?.createdAt || "") || 0)
              - (Date.parse(metaLeft?.updatedAt || metaLeft?.createdAt || "") || 0)
              || left.displayName.localeCompare(right.displayName)
            );
          case "author":
            return (left.author ?? "").localeCompare(right.author ?? "");
        }
      });
  }, [
    installed, search, creator, preset, sort, modType, enabled, ranked,
    minimumRating, maximumRating, vaultFor, favorites, favoriteCount, updatesCount,
  ]);

  return {
    search,
    setSearch,
    creator,
    setCreator,
    preset,
    choosePreset,
    modType,
    setModType,
    enabled,
    setEnabled,
    ranked,
    setRanked,
    minimumRating,
    setMinimumRating,
    maximumRating,
    setMaximumRating,
    sort,
    setSort,
    clearSearch,
    hiddenFilterCount,
    filtered,
  };
}
