//! Playable map bounds parsed from a map's `_script.lua` and `_save.lua`.
//!
//! Supreme Commander maps always sit on a power-of-two heightmap (`size = {W, H}`),
//! and some skirmish maps (such as `SCMP_015` Fields of Isis and `SCMP_013` Winter
//! Duel) restrict the active battlefield to a sub-rectangle by calling
//! `ScenarioFramework.SetPlayableArea(...)` in `_script.lua` against an entry in
//! `_save.lua`'s `Areas` table.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::lua_lex::{
    balanced_delim, find_lua_keyword, find_table_assignment, scan_ident, skip_comment,
    skip_quoted_string, skip_string, skip_ws_and_comments,
};
use super::navigation::Area;

/// The narrowest playable area, in ogrids per axis, the engine accepts.
const MIN_PLAYABLE_SPAN: i32 = 32;

/// Whether a scenario `type` is a skirmish map's: the only kind whose script's
/// playable area restricts the mesh and the previews.
pub fn is_skirmish_scenario(scenario_type: &str) -> bool {
    scenario_type.eq_ignore_ascii_case("skirmish")
}

/// FA's `ScenarioFramework.SetPlayableArea` snaps coordinates to 4-ogrid steps.
/// A rectangle whose four margins all sit within one snap of the map edge covers
/// the whole playable map rather than cropping a strip off it.
const EDGE_SNAP_OGRIDS: i32 = 4;

/// A skirmish map's playable rectangle in ogrids (`[x0, z0]` to `[x1, z1]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayableBounds {
    pub x0: i32,
    pub z0: i32,
    pub x1: i32,
    pub z1: i32,
}

impl PlayableBounds {
    /// Whether `(x, z)` in game/ogrid coordinates sits inside these bounds
    /// (inclusive of edges).
    pub fn contains(self, x: f32, z: f32) -> bool {
        x >= self.x0 as f32 && x <= self.x1 as f32 && z >= self.z0 as f32 && z <= self.z1 as f32
    }

    /// Convert to a floating-point [`Area`] for navigation mesh generation.
    pub fn as_area(self) -> Area {
        Area {
            x0: self.x0 as f32,
            z0: self.z0 as f32,
            x1: self.x1 as f32,
            z1: self.z1 as f32,
        }
    }

    /// Express the bounds as normalized `[x0, z0, x1, z1]` fractions in `0.0..=1.0`
    /// of the square preview of a map of `width` by `height` ogrids.
    ///
    /// The preview is square whatever the map's shape: a map that is not square
    /// is drawn at its own proportions, centred, with black bars on the short
    /// axis (X1CA_003, 2048 by 1024, fills the middle half of the rows). So both
    /// axes are measured in the long side, the short one shifted by half the
    /// difference.
    pub fn normalized(self, width: f32, height: f32) -> Option<[f32; 4]> {
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let side = width.max(height);
        let along = |value: i32, extent: f32| {
            ((value as f32).clamp(0.0, extent) + (side - extent) / 2.0) / side
        };
        let x0 = along(self.x0, width);
        let z0 = along(self.z0, height);
        let x1 = along(self.x1, width);
        let z1 = along(self.z1, height);
        (x1 > x0 && z1 > z0).then_some([x0, z0, x1, z1])
    }
}

/// Whether normalized `[x0, z0, x1, z1]` bounds are finite, inside `0.0..=1.0`,
/// and non-empty (`x1 > x0 && z1 > z0`).
pub fn is_valid_normalized_bounds([x0, z0, x1, z1]: [f32; 4]) -> bool {
    [x0, z0, x1, z1].into_iter().all(f32::is_finite)
        && x0 >= 0.0
        && z0 >= 0.0
        && x1 <= 1.0
        && z1 <= 1.0
        && x1 > x0
        && z1 > z0
}

/// True when `prefix` consists solely of whitespace/comments or a chain of
/// dotted Lua identifiers ending in `.` (e.g. `""`, `"ScenarioUtils."`,
/// `"Scenario."`).
fn is_dotted_path_prefix(prefix: &str) -> bool {
    let bytes = prefix.as_bytes();
    let mut i = skip_ws_and_comments(bytes, 0);
    if i == bytes.len() {
        return true;
    }
    loop {
        let Some(end) = scan_ident(bytes, i) else {
            return false;
        };
        i = skip_ws_and_comments(bytes, end);
        if bytes.get(i) != Some(&b'.') {
            return false;
        }
        i = skip_ws_and_comments(bytes, i + 1);
        if i == bytes.len() {
            return true;
        }
    }
}

/// The single area name passed to an active (uncommented) `SetPlayableArea` call
/// in a map's `_script.lua`, or `None` when none is set or when multiple distinct
/// areas or dynamic expressions are used.
pub fn playable_area_name(script: &str) -> Option<String> {
    const NEEDLE: &[u8] = b"SetPlayableArea";
    let bytes = script.as_bytes();
    let mut found: Option<String> = None;
    let mut pos = 0;

    while let Some(start) = find_lua_keyword(bytes, pos, NEEDLE) {
        let after = start + NEEDLE.len();
        pos = after;

        let i = skip_ws_and_comments(bytes, after);
        if bytes.get(i) != Some(&b'(') {
            continue;
        }
        let (args, end) = balanced_delim(script, i, b'(', b')')?;
        pos = end;

        let first_arg = first_top_level_arg(args)?;
        let name = extract_area_name(first_arg)?;
        match &found {
            None => found = Some(name),
            Some(prev) if prev == &name => {}
            Some(_) => return None,
        }
    }

    found
}

/// The area shown in the lobby. Some maps (DualGap Adaptive) set a fixed
/// starting area, then have separate helpers for expanding it during play.
/// Keep navigation on the stricter, static-only `playable_area_name` path.
pub fn initial_playable_area_name(script: &str) -> Option<String> {
    if let Some(name) = playable_area_name(script) {
        return Some(name);
    }

    // Only accept an unconditional first statement of OnStart. Looking for
    // the first call anywhere would pick a branch of a map option or a helper.
    let bytes = script.as_bytes();
    let mut pos = 0;
    while let Some(start) = find_lua_keyword(bytes, pos, b"function") {
        pos = skip_ws_and_comments(bytes, start + "function".len());
        let Some(end) = scan_ident(bytes, pos) else {
            continue;
        };
        if &script[pos..end] != "OnStart" {
            continue;
        }
        let args = skip_ws_and_comments(bytes, end);
        let (_, after) = balanced_delim(script, args, b'(', b')')?;
        let next = find_lua_keyword(bytes, after, b"function").unwrap_or(bytes.len());
        let body = &script[after..next];
        let call = find_lua_keyword(body.as_bytes(), 0, b"SetPlayableArea")?;
        if !is_dotted_path_prefix(&body[..call]) {
            return None;
        }
        let args = skip_ws_and_comments(body.as_bytes(), call + "SetPlayableArea".len());
        if body.as_bytes().get(args) != Some(&b'(') {
            return None;
        }
        return playable_area_name(body);
    }
    None
}

fn first_top_level_arg(args: &str) -> Option<&str> {
    let bytes = args.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_comment(bytes, i) {
            i = next;
            continue;
        }
        if let Some(next) = skip_string(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return Some(&args[..i]),
            _ => {}
        }
        i += 1;
    }
    (!args.trim().is_empty()).then_some(args)
}

fn unquote_literal(arg: &str) -> Option<String> {
    let bytes = arg.as_bytes();
    let start = skip_ws_and_comments(bytes, 0);
    let end = skip_quoted_string(bytes, start)?;
    let quote = bytes[start];
    if end < start + 2 || bytes[end - 1] != quote {
        return None;
    }
    if skip_ws_and_comments(bytes, end) != bytes.len() {
        return None;
    }
    let inner = &arg[start + 1..end - 1];
    // Reject empty names, embedded quotes, or an unclosed string whose final
    // quote was escaped by an odd run of trailing backslashes.
    let trailing_backslashes = inner.bytes().rev().take_while(|&b| b == b'\\').count();
    if inner.is_empty() || inner.contains(quote as char) || trailing_backslashes % 2 == 1 {
        return None;
    }
    Some(inner.to_owned())
}

fn extract_area_name(arg: &str) -> Option<String> {
    if let Some(name) = unquote_literal(arg) {
        return Some(name);
    }
    let bytes = arg.as_bytes();
    // `ScenarioUtils.AreaToRect('AREA_1')` or `AreaToRect("AREA_1")`
    if let Some(idx) = find_lua_keyword(bytes, 0, b"AreaToRect") {
        if is_dotted_path_prefix(&arg[..idx]) {
            let i = skip_ws_and_comments(bytes, idx + "AreaToRect".len());
            if let Some((inner, end)) = balanced_delim(arg, i, b'(', b')') {
                if skip_ws_and_comments(bytes, end) == bytes.len() {
                    return unquote_literal(inner);
                }
            }
        }
    }
    // `Areas.AREA_1`, `Scenario.Areas.AREA_1`, `Areas['AREA_1']`
    if let Some(idx) = find_lua_keyword(bytes, 0, b"Areas") {
        if is_dotted_path_prefix(&arg[..idx]) {
            let i = skip_ws_and_comments(bytes, idx + "Areas".len());
            if bytes.get(i) == Some(&b'.') {
                let start = skip_ws_and_comments(bytes, i + 1);
                let end = scan_ident(bytes, start)?;
                if skip_ws_and_comments(bytes, end) == bytes.len() {
                    return Some(arg[start..end].to_owned());
                }
            } else if let Some((inner, end)) = balanced_delim(arg, i, b'[', b']') {
                if skip_ws_and_comments(bytes, end) == bytes.len() {
                    return unquote_literal(inner);
                }
            }
        }
    }
    None
}

/// Slice out the body inside the `Areas = { ... }` table of a `_save.lua`
/// without allocating a copy of the whole file.
fn areas_block(save: &str) -> Option<&str> {
    find_table_assignment(save, 0, b"Areas").map(|(inner, _)| inner)
}

fn parse_rectangle(slice: &str) -> Option<Area> {
    let bytes = slice.as_bytes();
    let mut i = 0;
    while let Some(idx) = find_lua_keyword(bytes, i, b"RECTANGLE") {
        let j = skip_ws_and_comments(bytes, idx + "RECTANGLE".len());
        if let Some((inner, end)) = balanced_delim(slice, j, b'(', b')') {
            i = end;
            let mut numbers = inner
                .split(',')
                .map(|part| part.trim().parse::<f32>().ok().filter(|v| v.is_finite()));
            if let (Some(Some(x0)), Some(Some(z0)), Some(Some(x1)), Some(Some(z1))) = (
                numbers.next(),
                numbers.next(),
                numbers.next(),
                numbers.next(),
            ) {
                if numbers.next().is_none() {
                    return Some(Area { x0, z0, x1, z1 });
                }
            }
        } else if bytes.get(j) == Some(&b'(') {
            // A bracket that is never closed ends the search, as a table does
            // in `find_table_assignment`: the file is broken from there on.
            return None;
        } else {
            i = idx + "RECTANGLE".len();
        }
    }
    None
}

/// The `RECTANGLE( x0, z0, x1, z1 )` of `Areas[name]` in a `_save.lua`.
pub fn named_area(save: &str, name: &str) -> Option<Area> {
    let block = areas_block(save)?;
    let bytes = block.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        i = skip_ws_and_comments(bytes, i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b',' || bytes[i] == b';' {
            i += 1;
            continue;
        }
        if let Some(next) = skip_string(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'{' {
            if let Some((_, end)) = balanced_delim(block, i, b'{', b'}') {
                i = end;
                continue;
            }
        }
        // Entry key: `['NAME']`, `["NAME"]`, or bare `NAME`.
        let (key, next_i) = if bytes[i] == b'[' {
            let (inner, end) = balanced_delim(block, i, b'[', b']')?;
            (unquote_literal(inner), end)
        } else if let Some(end) = scan_ident(bytes, i) {
            (Some(block[i..end].to_owned()), end)
        } else {
            i += 1;
            continue;
        };
        i = skip_ws_and_comments(bytes, next_i);
        if bytes.get(i) != Some(&b'=') {
            continue;
        }
        i = skip_ws_and_comments(bytes, i + 1);
        if bytes.get(i) == Some(&b'{') {
            let (body, end) = balanced_delim(block, i, b'{', b'}')?;
            i = end;
            if key.as_deref() == Some(name) {
                return parse_rectangle(body);
            }
        }
    }
    None
}

/// Validate and clamp a candidate playable area for a skirmish map of `width` by
/// `height` ogrids ([`is_skirmish_scenario`] is the caller's to check). Returns
/// `None` when the area is too small, or it already covers the full map
/// (within a 4-ogrid edge snap).
pub fn resolve_playable_area(width: i32, height: i32, area: Area) -> Option<PlayableBounds> {
    if width <= 0
        || height <= 0
        || !area.x0.is_finite()
        || !area.z0.is_finite()
        || !area.x1.is_finite()
        || !area.z1.is_finite()
    {
        return None;
    }
    let x0 = area.x0.round().clamp(0.0, width as f32) as i32;
    let z0 = area.z0.round().clamp(0.0, height as f32) as i32;
    let x1 = area.x1.round().clamp(0.0, width as f32) as i32;
    let z1 = area.z1.round().clamp(0.0, height as f32) as i32;
    if x1 - x0 <= MIN_PLAYABLE_SPAN || z1 - z0 <= MIN_PLAYABLE_SPAN {
        return None;
    }
    if x0 <= EDGE_SNAP_OGRIDS
        && z0 <= EDGE_SNAP_OGRIDS
        && x1 >= width - EDGE_SNAP_OGRIDS
        && z1 >= height - EDGE_SNAP_OGRIDS
    {
        return None;
    }
    Some(PlayableBounds { x0, z0, x1, z1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three steps end to end, from a script's and a save's text.
    fn resolve_playable_bounds(
        scenario_type: &str,
        width: i32,
        height: i32,
        script: &str,
        save: &str,
    ) -> Option<PlayableBounds> {
        if !is_skirmish_scenario(scenario_type) {
            return None;
        }
        let name = playable_area_name(script)?;
        resolve_playable_area(width, height, named_area(save, &name)?)
    }

    const ISIS_SAVE: &str = r#"
Scenario = {
    next_area_id = '4',
    --[[
        Areas
    ]]--
    Areas = {
        ['OTHER_AREA'] = {
            ['rectangle'] = RECTANGLE( 10, 10, 100, 100 ),
        },
        ['AREA_1'] = {
            ['rectangle'] = RECTANGLE( 4, 120, 508, 396 ),
        },
    },
    MasterChain = {
        ['_MASTERCHAIN_'] = {
            Markers = {},
        },
    },
}
"#;

    #[test]
    fn lobby_uses_the_initial_area_before_optional_expansion() {
        let script = r#"
            -- function OnStart() ScenarioFramework.SetPlayableArea('FAKE') end
            function OnStart()
                -- activate the map expansion code
                ScenarioFramework.SetPlayableArea('AREA_1' , false)
                if Expand_StartupCheck() then ForkThread(Expand) end
            end
            function Expand() ScenarioFramework.SetPlayableArea('AREA_4', false) end
            function Modify(area) ScenarioFramework.SetPlayableArea(area, false) end
        "#;
        assert_eq!(playable_area_name(script), None);
        assert_eq!(
            initial_playable_area_name(script).as_deref(),
            Some("AREA_1")
        );
        let spaced = script.replace(".SetPlayableArea(", " . SetPlayableArea --[[note]] (");
        assert_eq!(
            initial_playable_area_name(&spaced).as_deref(),
            Some("AREA_1")
        );
        let conditional = "function OnStart() if opt then ScenarioFramework.SetPlayableArea('A')
            else ScenarioFramework.SetPlayableArea('B') end end";
        assert_eq!(initial_playable_area_name(conditional), None);
    }

    #[test]
    fn active_set_playable_area_forms_resolve_the_named_rectangle() {
        let scripts = [
            "function OnPopulate()\n  ScenarioFramework.SetPlayableArea('AREA_1' , false)\nend",
            "function OnPopulate()\n  ScenarioFramework.SetPlayableArea(ScenarioUtils.AreaToRect(\"AREA_1\"))\nend",
            "function OnPopulate()\n  ScenarioFramework.SetPlayableArea(Areas.AREA_1, false)\nend",
        ];
        for script in scripts {
            assert_eq!(
                resolve_playable_bounds("skirmish", 512, 512, script, ISIS_SAVE),
                Some(PlayableBounds {
                    x0: 4,
                    z0: 120,
                    x1: 508,
                    z1: 396,
                }),
                "script: {script}"
            );
        }
    }

    #[test]
    fn commented_dynamic_non_skirmish_and_full_map_areas_are_ignored() {
        // SCMP_016..SCMP_040 ship with a commented-out SetPlayableArea call.
        let line_commented =
            "function OnPopulate()\n  --ScenarioFramework.SetPlayableArea(ScenarioUtils.AreaToRect('AREA_1'))\nend";
        assert_eq!(
            resolve_playable_bounds("skirmish", 512, 512, line_commented, ISIS_SAVE),
            None
        );

        let block_commented =
            "function OnPopulate()\n  --[[ ScenarioFramework.SetPlayableArea('AREA_1', false) ]]\nend";
        assert_eq!(
            resolve_playable_bounds("skirmish", 512, 512, block_commented, ISIS_SAVE),
            None
        );

        // Adaptive/dynamic maps switching between multiple distinct areas must not guess one.
        let multiple = r#"
            function OnPopulate()
                if opt then
                    ScenarioFramework.SetPlayableArea('AREA_1', false)
                else
                    ScenarioFramework.SetPlayableArea('OTHER_AREA', false)
                end
            end
        "#;
        assert_eq!(
            resolve_playable_bounds("skirmish", 512, 512, multiple, ISIS_SAVE),
            None
        );

        // Dynamic variable argument must not match.
        let dynamic = "ScenarioFramework.SetPlayableArea(chosenArea, false)";
        assert_eq!(playable_area_name(dynamic), None);

        // Non-skirmish (campaign/co-op) maps are excluded.
        let active = "ScenarioFramework.SetPlayableArea('AREA_1', false)";
        assert_eq!(
            resolve_playable_bounds("campaign_coop", 512, 512, active, ISIS_SAVE),
            None
        );

        // Full-map (or 4-ogrid edge-snap only) rectangles and sub-32x32 areas return None.
        let full_save = "Scenario = { Areas = { ['AREA_1'] = { ['rectangle'] = RECTANGLE( 4, 4, 508, 508 ) } } }";
        assert_eq!(
            resolve_playable_bounds("skirmish", 512, 512, active, full_save),
            None
        );
        let tiny_save =
            "Scenario = { Areas = { ['AREA_1'] = { ['rectangle'] = RECTANGLE( 0, 0, 32, 32 ) } } }";
        assert_eq!(
            resolve_playable_bounds("skirmish", 512, 512, active, tiny_save),
            None
        );
    }

    #[test]
    fn scanner_handles_string_literals_non_string_keys_comments_and_rejects_compound_or_non_finite()
    {
        assert_eq!(
            playable_area_name(
                "function OnPopulate()\n  LOG(\"ScenarioFramework.SetPlayableArea('AREA_1')\")\nend"
            ),
            None
        );
        assert_eq!(
            playable_area_name(
                "function OnPopulate()\n  LOG(\"SetPlayableArea(x)\")\n  ScenarioFramework.SetPlayableArea('AREA_1', false)\nend"
            ),
            Some("AREA_1".into())
        );
        assert_eq!(
            playable_area_name("ScenarioFramework.SetPlayableArea(cond and AreaToRect('AREA_1'))"),
            None
        );
        assert_eq!(
            playable_area_name("ScenarioFramework.SetPlayableArea(MyAreaToRect('AREA_1'))"),
            None
        );
        assert_eq!(
            playable_area_name("ScenarioFramework.SetPlayableArea(cond and Areas.AREA_1)"),
            None
        );
        assert_eq!(
            playable_area_name(
                "ScenarioFramework.SetPlayableArea( -- comment\n 'AREA_1' --[[note]], false)"
            ),
            Some("AREA_1".into())
        );

        let tricky_save = r#"
Scenario = {
    Areas = {
        [1] = { ['rectangle'] = RECTANGLE(1, 2, 3, 4) },
        note = "['AREA_1'] = { ['rectangle'] = RECTANGLE(1, 2, 3, 4) }",
        ['AREA_1'] --[[c1]] = -- c2
        {
            ['rectangle'] = RECTANGLE( 4, 120, 508, 396 ),
        },
    },
}
"#;
        assert_eq!(
            named_area(tricky_save, "AREA_1"),
            Some(Area {
                x0: 4.0,
                z0: 120.0,
                x1: 508.0,
                z1: 396.0,
            })
        );

        let inf_save =
            "Scenario = { Areas = { ['AREA_1'] = { ['rectangle'] = RECTANGLE(0, 0, inf, 512) } } }";
        assert_eq!(named_area(inf_save, "AREA_1"), None);

        let nan_save =
            "Scenario = { Areas = { ['AREA_1'] = { ['rectangle'] = RECTANGLE(0, 0, NaN, 512) } } }";
        assert_eq!(named_area(nan_save, "AREA_1"), None);
    }

    #[test]
    fn a_rectangle_that_is_never_closed_ends_the_search() {
        let area = |body: &str| {
            named_area(
                &format!("Scenario = {{ Areas = {{ ['AREA_1'] = {{ {body} }} }} }}"),
                "AREA_1",
            )
        };
        assert_eq!(area("RECTANGLE( 1, 2, RECTANGLE(1, 2, 3, 4)"), None);

        // The bare word is not a rectangle, and the one after it still counts.
        assert_eq!(
            area("RECTANGLE, ['rectangle'] = RECTANGLE(1, 2, 3, 4)"),
            Some(Area {
                x0: 1.0,
                z0: 2.0,
                x1: 3.0,
                z1: 4.0,
            })
        );
    }

    #[test]
    fn moho_hash_comments_and_unterminated_quotes_do_not_corrupt_scanning() {
        // Moho Lua 5.0 treats `#` as a line comment.
        assert_eq!(
            playable_area_name(
                "function OnPopulate()\n  #ScenarioFramework.SetPlayableArea('AREA_1', false)\nend"
            ),
            None
        );

        // An apostrophe inside a `#` comment must not open a quoted string that
        // swallows subsequent active calls or `Areas` tables.
        assert_eq!(
            playable_area_name(
                "# Author's custom skirmish script\nfunction OnPopulate()\n  ScenarioFramework.SetPlayableArea('AREA_1', false)\nend"
            ),
            Some("AREA_1".into())
        );

        let hash_comment_save = "# Author's save file\nScenario = { Areas = { ['AREA_1'] = { ['rectangle'] = RECTANGLE( 4, 120, 508, 396 ) } } }";
        assert_eq!(
            named_area(hash_comment_save, "AREA_1"),
            Some(Area {
                x0: 4.0,
                z0: 120.0,
                x1: 508.0,
                z1: 396.0,
            })
        );

        // Quoted strings cannot span unescaped newlines in Lua.
        assert_eq!(
            playable_area_name(
                "local note = 'unterminated\nScenarioFramework.SetPlayableArea('AREA_1', false)"
            ),
            Some("AREA_1".into())
        );
    }

    #[test]
    fn a_map_that_is_not_square_is_measured_in_its_letterboxed_preview() {
        let middle_half = PlayableBounds {
            x0: 128,
            z0: 128,
            x1: 384,
            z1: 384,
        };
        assert_eq!(
            middle_half.normalized(512.0, 512.0),
            Some([0.25, 0.25, 0.75, 0.75])
        );

        // 1024 by 512 fills the middle half of the preview's rows.
        let wide = PlayableBounds {
            x0: 0,
            z0: 128,
            x1: 1024,
            z1: 384,
        };
        assert_eq!(
            wide.normalized(1024.0, 512.0),
            Some([0.0, 0.375, 1.0, 0.625])
        );

        // 512 by 1024 fills the middle half of its columns.
        let tall = PlayableBounds {
            x0: 128,
            z0: 0,
            x1: 384,
            z1: 1024,
        };
        assert_eq!(
            tall.normalized(512.0, 1024.0),
            Some([0.375, 0.0, 0.625, 1.0])
        );
    }
}
