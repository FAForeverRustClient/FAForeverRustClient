//! What a build flow's entries are, and the colour each kind is drawn in.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlowCategory {
    Acu,
    Factory,
    Engie,
    Mex,
    Power,
    Structure,
    Unit,
    Bomber,
    Interceptor,
}

impl FlowCategory {
    /// Design token name without `--color-`, matching `tokens.css`.
    pub fn color_token(self) -> &'static str {
        match self {
            Self::Acu => "bo-acu",
            Self::Factory => "bo-factory",
            Self::Engie => "bo-engie",
            Self::Mex => "bo-mex",
            Self::Power => "bo-power",
            Self::Structure => "bo-structure",
            Self::Unit => "bo-unit",
            Self::Bomber => "bo-bomber",
            Self::Interceptor => "bo-interceptor",
        }
    }
}
