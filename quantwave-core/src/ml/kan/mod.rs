//! Kolmogorov-Arnold Networks (KAN) for financial indicator synthesis.

pub mod layer;
pub mod network;
pub mod symbolic;
pub mod trainer;

pub use layer::{KanLayer, silu};
pub use network::{KanIndicator, KanNetwork};
pub use symbolic::{SymbolicTerm, extract_feature_importance, extract_symbolic_formula};
pub use trainer::{KanTrainerConfig, KanTrainingHistory, partial_fit_kan_step, train_kan_network};
