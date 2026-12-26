//! The shaders of the web client (`build/shaders.rs`) and which of them a
//! map's ground and props ask for (`techniqueFor`, `meshTechniqueFor`).

include!(concat!(env!("OUT_DIR"), "/map3d_shaders.rs"));

/// A kind of decal, by what it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecalPass {
    Normals,
    GlowMask,
    Albedo,
    AlbedoXp,
    Glow,
    WaterAlbedo,
}

impl DecalPass {
    pub fn of_kind(kind: i32) -> Option<Self> {
        Some(match kind {
            1 => Self::Albedo,
            2 | 7 => Self::Normals,
            4 => Self::WaterAlbedo,
            6 => Self::Glow,
            8 => Self::GlowMask,
            9 => Self::AlbedoXp,
            _ => return None,
        })
    }

    pub fn fragment(self) -> String {
        let call = match self {
            Self::Normals => return DECAL_NORMALS.to_owned(),
            Self::Albedo => "color=decalAlbedo();",
            Self::AlbedoXp => "color=decalAlbedoXP();",
            Self::GlowMask => "color=decalGlowMask();",
            Self::Glow => "color=decalGlow();",
            Self::WaterAlbedo => "color=decalWaterAlbedo();",
        };
        DECAL_COLOUR.replace("@PASS@", call)
    }
}

/// How the ground of a map is lit.
#[derive(Debug, PartialEq, Eq)]
pub struct TerrainTechnique {
    /// The names of the parts its shader is made of.
    family: &'static str,
    pub defines: Vec<String>,
    /// The map asks for something this has no port of, and gets the usual one.
    pub substitute: bool,
}

impl TerrainTechnique {
    pub fn normals(&self) -> String {
        TERRAIN_NORMALS.replace("@FAMILY@", &self.source())
    }

    pub fn colour(&self) -> String {
        TERRAIN_COLOUR.replace("@FAMILY@", &self.source())
    }

    fn source(&self) -> String {
        match self.family {
            "TTERRAIN" => TTERRAIN.to_owned(),
            "TGLOW" => TGLOW.to_owned(),
            "T000" => T000.to_owned(),
            "T001" => T001.to_owned(),
            "T100" => [BLENDING, T100].concat(),
            "T200" => [BLENDING, T200].concat(),
            "T301" => [BLENDING, T301].concat(),
            "T400" => [BLENDING, T400].concat(),
            _ => TTERRAINXP.to_owned(),
        }
    }
}

pub fn terrain_technique(name: &str) -> TerrainTechnique {
    let plain = |family, defines: Vec<String>| TerrainTechnique {
        family,
        defines,
        substitute: false,
    };
    match name {
        "TTerrain" => return plain("TTERRAIN", vec![]),
        "TTerrainXP" => return plain("TTERRAINXP", vec![]),
        "TTerrainXPExt" => return plain("T000", vec!["HALF_RANGE".into()]),
        "TTerrainGlow" => return plain("TGLOW", vec![]),
        "Terrain301" => return plain("T301", vec![]),
        _ => {}
    }
    numbered(name)
        .and_then(|(hundreds, half, macro_blend, sides)| {
            let mut defines = vec![format!("MACRO {macro_blend}")];
            if half {
                defines.push("HALF_RANGE".into());
            }
            match sides {
                Some('T') => defines.push("TRIPLANAR".into()),
                Some(_) => defines.push("BIPLANAR".into()),
                None => {}
            }
            Some(match hundreds {
                '0' if macro_blend == '0' && sides.is_none() => plain("T000", defines),
                '0' if macro_blend == '1' && sides.is_none() => plain("T001", defines),
                '1' if sides != Some('T') => plain("T100", defines),
                '2' => plain("T200", defines),
                '4' if !half && sides != Some('B') => plain("T400", defines),
                _ => return None,
            })
        })
        .unwrap_or(TerrainTechnique {
            family: "TTERRAINXP",
            defines: vec![],
            substitute: true,
        })
}

/// `Terrain`, a hundred of 0, 1, 2 or 4, then 0 or 5, then 0 to 2, and perhaps
/// a B or a T.
fn numbered(name: &str) -> Option<(char, bool, char, Option<char>)> {
    let mut rest = name.strip_prefix("Terrain")?.chars();
    let hundreds = rest.next().filter(|c| matches!(c, '0' | '1' | '2' | '4'))?;
    let half = rest.next().filter(|c| matches!(c, '0' | '5'))? == '5';
    let macro_blend = rest.next().filter(|c| matches!(c, '0'..='2'))?;
    let sides = match rest.next() {
        None => None,
        Some(side @ ('B' | 'T')) => Some(side),
        Some(_) => return None,
    };
    rest.next()
        .is_none()
        .then_some((hundreds, half, macro_blend, sides))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeshShadow {
    Solid,
    Clip,
    None,
}

/// How a prop's mesh is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshTechnique {
    pub defines: &'static [&'static str],
    /// Drawn where the colour's alpha, of 255, is above this.
    pub alpha_ref: f32,
    /// Mixed with what is behind it.
    pub blend: bool,
    /// Its alpha is how much it glows.
    pub glows: bool,
    /// Drawn after the water.
    pub late: bool,
    pub shadow: MeshShadow,
}

/// `None` for what the game draws nothing of on a map: shields and markers.
pub fn mesh_technique(shader: &str) -> Option<MeshTechnique> {
    let cut = |alpha_ref: u8, defines| MeshTechnique {
        defines,
        alpha_ref: f32::from(alpha_ref),
        blend: false,
        glows: false,
        late: false,
        shadow: MeshShadow::Clip,
    };
    let solid = |defines| MeshTechnique {
        defines,
        alpha_ref: -1.,
        blend: false,
        glows: true,
        late: false,
        shadow: MeshShadow::Solid,
    };
    let clutter = |defines, late| MeshTechnique {
        late,
        shadow: MeshShadow::None,
        ..cut(0x70, defines)
    };
    const SWAYING: &[&str] = &["CLUTTER", "SWAY 0.1", "SWAY_SPEED 0.0625"];
    Some(match shader.to_lowercase().as_str() {
        "normalmappedalpha" | "tmeshalpha" => cut(0x80, &["NORMAL_MAPPED"]),
        "normalmappedalphanoshadow" => MeshTechnique {
            late: true,
            shadow: MeshShadow::None,
            ..cut(0x80, &["NORMAL_MAPPED"])
        },
        "undulatingnormalmappedalpha" => {
            cut(0x80, &["NORMAL_MAPPED", "SWAY 0.003", "SWAY_SPEED 0.05"])
        }
        "bloatingnormalmappedalpha" => MeshTechnique {
            late: true,
            ..cut(0x80, &["NORMAL_MAPPED", "BLOATING"])
        },
        "normalmappedglow" | "tmeshglow" => solid(&["NORMAL_MAPPED", "GLOW"]),
        "normalmappedterrain" | "tmeshterrain" => solid(&["TERRAIN_LIKE"]),
        "vertexnormal" | "tmeshnonormals" => MeshTechnique {
            blend: true,
            ..cut(0x23, &["VERTEX_NORMAL"])
        },
        "clutter" => clutter(&["CLUTTER"], true),
        "underwaterclutter" => clutter(&["CLUTTER"], false),
        "undulatingclutter" => clutter(SWAYING, true),
        "underwaterundulatingclutter" => clutter(SWAYING, false),
        "unit" | "simple" | "team" => solid(&["UNIT_UEF"]),
        "aeon" => solid(&["UNIT_AEON"]),
        "aeonczar" => solid(&["UNIT_AEON_CZAR"]),
        "insect" => solid(&["UNIT_INSECT"]),
        "seraphim" => solid(&["UNIT_SERAPHIM"]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_find_their_terrain_shader_and_unknown_ones_get_the_usual() {
        let known = terrain_technique("Terrain151B");
        assert_eq!(known.family, "T100");
        assert_eq!(known.defines, ["MACRO 1", "HALF_RANGE", "BIPLANAR"]);
        assert!(!known.substitute);
        for unknown in [
            "Terrain002",
            "Terrain100T",
            "Terrain450",
            "Terrain1000",
            "x",
        ] {
            let technique = terrain_technique(unknown);
            assert_eq!(
                (technique.family, technique.substitute),
                ("TTERRAINXP", true)
            );
        }
    }

    #[test]
    fn nothing_of_the_page_is_left_in_a_shader() {
        for name in [
            "TTerrain",
            "TTerrainXP",
            "TTerrainGlow",
            "Terrain000",
            "Terrain001",
            "Terrain100",
            "Terrain200",
            "Terrain301",
            "Terrain400",
        ] {
            let technique = terrain_technique(name);
            for source in [technique.normals(), technique.colour()] {
                assert!(!source.contains('@') && !source.contains("${"), "{name}");
            }
        }
        assert!(DecalPass::Glow.fragment().contains("color=decalGlow();"));
    }
}
