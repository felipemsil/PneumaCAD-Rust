//! Partes da engenharia que a interface usa nesta versão: catálogo de conexões e totais da rede.
//! O dimensionamento completo (engineering.py, calculator.py, checks.py) ainda não foi portado.
use crate::model::Project;

/// Chaves do catálogo de conexões (engineering.FITTINGS), aceitas em `props.fittings`.
pub const FITTING_KEYS: [&str; 16] = [
    "tee_run_threaded",
    "tee_run_flanged",
    "tee_branch_threaded",
    "tee_branch_flanged",
    "gate_valve_threaded",
    "gate_valve_flanged",
    "globe_valve_threaded",
    "globe_valve_flanged",
    "elbow_90_threaded",
    "elbow_90_flanged",
    "bend_90_long_threaded",
    "bend_90_long_flanged",
    "bend_45_threaded",
    "bend_45_flanged",
    "bend_180_long_threaded",
    "bend_180_long_flanged",
];

pub fn is_fitting(key: &str) -> bool {
    FITTING_KEYS.contains(&key)
}

/// Totais mostrados na barra de estado: tronco (m), ramais (m) e consumo (m³/h).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub main_m: f64,
    pub branch_m: f64,
    pub demand_m3h: f64,
    pub consumers: usize,
}

pub fn totals(p: &Project) -> Totals {
    Totals {
        main_m: p.elements.iter().filter(|e| e.kind == "pipe").map(|e| e.length_3d_m()).sum(),
        branch_m: p.elements.iter().filter(|e| e.kind == "branch").map(|e| e.length_3d_m()).sum(),
        demand_m3h: p.demand_m3h(),
        consumers: p.elements.iter().filter(|e| e.kind == "consumer").count(),
    }
}
