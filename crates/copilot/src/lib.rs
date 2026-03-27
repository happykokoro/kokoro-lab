pub mod context;
pub mod factor_advisor;
pub mod risk_explainer;
pub mod strategy_generator;
pub mod trace_analyzer;
pub mod types;

pub use context::CopilotContext;
pub use factor_advisor::FactorAdvisor;
pub use risk_explainer::RiskExplainer;
pub use strategy_generator::StrategyGenerator;
pub use trace_analyzer::TraceAnalyzer;
pub use types::{AnalysisResult, CopilotMessage, CopilotRole, Recommendation};
