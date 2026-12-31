//! Engenharia da rede (porta de engineering.py e calculator.py da versão em Python).
//!
//! Equações e tabelas do material didático (eca0001, aula 03/04, slides 45 a 60): comprimentos em
//! m, vazões em m³/h, diâmetros internos em mm e pressões em kgf/cm². O catálogo reproduz o
//! material didático; não é declaração de conformidade com normas vigentes. Não há balanceamento
//! hidráulico de anéis: o cálculo é de um percurso.
use crate::model::Project;
use std::collections::BTreeMap;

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

const COEFFICIENT: f64 = 1.663785e-3;
const FLOW_EXPONENT: f64 = 1.85;

/// Tubos: (nominal em polegadas, diâmetro interno em mm). Compara-se o calculado com o interno.
pub const PIPES: [(&str, f64); 16] = [
    ("1/4", 9.2),
    ("3/8", 12.6),
    ("1/2", 15.8),
    ("3/4", 21.0),
    ("1", 26.1),
    ("1 1/4", 35.1),
    ("1 1/2", 40.9),
    ("2", 52.5),
    ("2 1/2", 62.7),
    ("3", 77.9),
    ("3 1/2", 90.1),
    ("4", 102.3),
    ("5", 128.2),
    ("6", 154.1),
    ("8", 202.7),
    ("10", 254.5),
];

/// Diâmetro externo padronizado do tubo de aço (NBR 5590 / ASME B36.10), em mm.
const OUTSIDE: [(&str, f64); 16] = [
    ("1/4", 13.7),
    ("3/8", 17.1),
    ("1/2", 21.3),
    ("3/4", 26.7),
    ("1", 33.4),
    ("1 1/4", 42.2),
    ("1 1/2", 48.3),
    ("2", 60.3),
    ("2 1/2", 73.0),
    ("3", 88.9),
    ("3 1/2", 101.6),
    ("4", 114.3),
    ("5", 141.3),
    ("6", 168.3),
    ("8", 219.1),
    ("10", 273.1),
];

/// Nominais da tabela de comprimentos equivalentes (slide 49), na ordem das colunas.
const FITTING_NOMINALS: [&str; 14] = ["1/2", "3/4", "1", "1 1/4", "1 1/2", "2", "2 1/2", "3", "3 1/2", "4", "5", "6", "8", "10"];

/// Singularidade: chave, nome, ligação e comprimentos equivalentes (m) por nominal; None = sem dado
/// no material (nunca comprimento zero).
pub struct Fitting {
    pub key: &'static str,
    pub label: &'static str,
    pub connection: &'static str,
    values: [Option<f64>; 14],
}

const N: Option<f64> = None;

macro_rules! f {
    ($($v:expr),*) => { [$(o($v)),*] };
}

const fn o(v: f64) -> Option<f64> {
    if v < 0.0 { None } else { Some(v) }
}

/// −1 marca célula vazia na tabela abaixo.
pub const FITTINGS: [Fitting; 16] = [
    Fitting { key: "tee_run_threaded", label: "Tê com fluxo em linha", connection: "roscada", values: f!(0.52, 0.73, 0.99, 1.4, 1.7, 2.3, 2.8, 3.7, 4.45, 5.2, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "tee_run_flanged", label: "Tê com fluxo em linha", connection: "flangeada", values: f!(0.21, 0.25, 0.30, 0.4, 0.45, 0.55, 0.58, 0.67, 0.74, 0.85, 1.0, 1.2, 1.4, 1.6) },
    Fitting { key: "tee_branch_threaded", label: "Tê com fluxo pelo ramal", connection: "roscada", values: f!(1.3, 1.6, 2.0, 2.7, 3.0, 3.7, 3.9, 5.2, 5.8, 6.4, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "tee_branch_flanged", label: "Tê com fluxo pelo ramal", connection: "flangeada", values: f!(0.61, 0.80, 1.0, 1.3, 1.6, 2.0, 2.3, 2.9, 3.3, 3.7, 4.6, 5.5, 7.3, 9.1) },
    Fitting { key: "gate_valve_threaded", label: "Válvula gaveta", connection: "roscada", values: f!(0.17, 0.20, 0.25, 0.34, 0.37, 0.46, 0.52, 0.58, 0.67, 0.76, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "gate_valve_flanged", label: "Válvula gaveta", connection: "flangeada", values: [N, N, N, N, N, o(0.80), o(0.83), o(0.85), o(0.86), o(0.88), o(0.95), o(0.98), o(0.98), o(0.98)] },
    Fitting { key: "globe_valve_threaded", label: "Válvula globo", connection: "roscada", values: f!(6.7, 7.3, 8.8, 11.3, 12.8, 16.5, 18.9, 24.0, 27.25, 33.5, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "globe_valve_flanged", label: "Válvula globo", connection: "flangeada", values: f!(11.6, 12.2, 13.7, 16.5, 18.0, 21.4, 23.5, 28.7, 32.65, 36.6, 45.7, 47.9, 49.3, 94.5) },
    Fitting { key: "elbow_90_threaded", label: "Cotovelo comum 90°", connection: "roscada", values: f!(1.1, 1.34, 1.58, 2.0, 2.25, 2.6, 2.8, 3.4, 3.7, 4.0, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "elbow_90_flanged", label: "Cotovelo comum 90°", connection: "flangeada", values: f!(0.30, 0.37, 0.50, 0.62, 0.73, 0.95, 1.1, 1.3, 1.55, 1.8, 2.2, 2.7, 3.7, 4.3) },
    Fitting { key: "bend_90_long_threaded", label: "Curva 90° de raio longo", connection: "roscada", values: f!(0.67, 0.70, 0.83, 0.98, 1.0, 1.1, 1.1, 1.2, 1.3, 1.4, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "bend_90_long_flanged", label: "Curva 90° de raio longo", connection: "flangeada", values: f!(0.33, 0.40, 0.49, 0.61, 0.70, 0.83, 0.88, 1.0, 1.15, 1.3, 1.5, 1.7, 2.1, 2.4) },
    Fitting { key: "bend_45_threaded", label: "Curva 45°", connection: "roscada", values: f!(0.21, 0.28, 0.39, 0.52, 0.64, 0.83, 0.97, 1.2, 1.45, 1.7, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "bend_45_flanged", label: "Curva 45°", connection: "flangeada", values: f!(0.14, 0.18, 0.25, 0.34, 0.40, 0.52, 0.61, 0.8, 0.95, 1.1, 1.4, 1.7, 2.3, 2.7) },
    Fitting { key: "bend_180_long_threaded", label: "Curva 180° de raio longo", connection: "roscada", values: f!(1.1, 1.3, 1.6, 2.0, 2.3, 2.6, 2.8, 3.4, 3.7, 4.0, -1.0, -1.0, -1.0, -1.0) },
    Fitting { key: "bend_180_long_flanged", label: "Curva 180° de raio longo", connection: "flangeada", values: f!(0.34, 0.40, 0.49, 0.61, 0.70, 0.83, 0.88, 1.00, 1.15, 1.3, 1.5, 1.7, 2.1, 2.4) },
];

pub fn fitting(key: &str) -> Option<&'static Fitting> {
    FITTINGS.iter().find(|f| f.key == key)
}

impl Fitting {
    /// Comprimento equivalente (m) para o nominal; None quando o material não dá o valor.
    pub fn equivalent_m(&self, nominal: &str) -> Option<f64> {
        FITTING_NOMINALS.iter().position(|n| *n == nominal).and_then(|i| self.values[i])
    }
}

/// Diâmetro interno (mm) do nominal na tabela de tubos; None fora da tabela.
pub fn internal_mm(nominal: &str) -> Option<f64> {
    PIPES.iter().find(|(n, _)| *n == nominal.trim()).map(|(_, v)| *v)
}

/// Diâmetro externo (mm) do nominal; None fora da tabela.
pub fn outside_mm(nominal: &str) -> Option<f64> {
    OUTSIDE.iter().find(|(n, _)| *n == nominal.trim()).map(|(_, v)| *v)
}

pub fn is_known_nominal(nominal: &str) -> bool {
    internal_mm(nominal).is_some()
}

/// Polegadas do diâmetro nominal ("1 1/2" → 1,5); None para texto livre.
pub fn nominal_inches(nominal: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in nominal.replace('-', " ").split_whitespace() {
        total += match part.split_once('/') {
            Some((a, b)) => {
                let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
                if b == 0.0 {
                    return None;
                }
                a / b
            }
            None => part.parse::<f64>().ok()?,
        };
    }
    (total != 0.0).then_some(total)
}

fn finite(v: f64, name: &str, positive: bool) -> Result<f64, String> {
    if !v.is_finite() || v < 0.0 || (positive && v <= 0.0) {
        let cond = if positive { "maior que" } else { "maior ou igual a" };
        return Err(format!("{name} deve ser finito e {cond} 0."));
    }
    Ok(v)
}

fn exp_checked(v: f64) -> Result<f64, String> {
    let r = v.exp();
    if r.is_finite() { Ok(r) } else { Err("O resultado excede o intervalo numérico suportado.".into()) }
}

/// Diâmetro interno requerido (mm), pela equação do slide 45. Q e L podem ser zero; P e ΔP > 0.
pub fn diameter_mm(flow_m3h: f64, length_m: f64, pressure: f64, drop: f64) -> Result<f64, String> {
    let q = finite(flow_m3h, "Vazão", false)?;
    let l = finite(length_m, "Comprimento", false)?;
    let p = finite(pressure, "Pressão", true)?;
    let d = finite(drop, "Perda de carga", true)?;
    if q == 0.0 || l == 0.0 {
        return Ok(0.0);
    }
    exp_checked(10f64.ln() + (COEFFICIENT.ln() + FLOW_EXPONENT * q.ln() + l.ln() - d.ln() - p.ln()) / 5.0)
}

/// Perda de carga (kgf/cm²) no diâmetro dado: a mesma equação, rearranjada.
pub fn pressure_drop(flow_m3h: f64, length_m: f64, pressure: f64, diameter_mm: f64) -> Result<f64, String> {
    let q = finite(flow_m3h, "Vazão", false)?;
    let l = finite(length_m, "Comprimento", false)?;
    let p = finite(pressure, "Pressão", true)?;
    let d = finite(diameter_mm, "Diâmetro", true)?;
    if q == 0.0 || l == 0.0 {
        return Ok(0.0);
    }
    exp_checked(COEFFICIENT.ln() + FLOW_EXPONENT * q.ln() + l.ln() - p.ln() - 5.0 * (d.ln() - 10f64.ln()))
}

/// Vazão de projeto: Qbase × (1 + expansão/100) (slide 47).
pub fn design_flow(base_m3h: f64, expansion_percent: f64) -> Result<f64, String> {
    let base = finite(base_m3h, "Vazão base", false)?;
    let expansion = finite(expansion_percent, "Expansão", false)?;
    if base == 0.0 {
        return Ok(0.0);
    }
    exp_checked(base.ln() + (expansion / 100.0).ln_1p())
}

/// Soma quantidade × comprimento equivalente das singularidades (slide 49) para o nominal.
pub fn equivalent_length_m(nominal: &str, counts: &BTreeMap<String, u32>) -> Result<f64, String> {
    if !is_known_nominal(nominal) {
        return Err(format!("Diâmetro nominal desconhecido: {nominal}."));
    }
    let mut total = 0.0;
    for (key, &count) in counts {
        let f = fitting(key).ok_or_else(|| format!("Singularidade desconhecida: {key}."))?;
        if count == 0 {
            continue;
        }
        let v = f.equivalent_m(nominal).ok_or_else(|| {
            format!("A tabela de comprimentos equivalentes não fornece {} ({}) para {nominal} pol.", f.label, f.connection)
        })?;
        total += count as f64 * v;
    }
    Ok(total)
}

/// Resultado do dimensionamento de um percurso.
#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    pub flow_m3h: f64,
    pub length_m: f64,
    pub equivalent_m: f64,
    pub total_m: f64,
    pub diameter_mm: f64,
    pub nominal: &'static str,
    pub internal_mm: f64,
    pub actual_drop: f64,
}

/// Entradas do dimensionamento (como no Python: base, expansion, length, pressure, drop).
#[derive(Clone, Debug, PartialEq)]
pub struct RunInputs {
    pub base: f64,
    pub expansion: f64,
    pub length: f64,
    pub pressure: f64,
    pub drop: f64,
}

/// Menor tubo que atende, com o comprimento equivalente recalculado para cada nominal candidato.
/// Nominais sem dado de alguma singularidade usada são pulados (não se inventa valor).
pub fn calculate_run(i: &RunInputs, counts: &BTreeMap<String, u32>) -> Result<RunResult, String> {
    let flow = design_flow(i.base, i.expansion)?;
    if flow <= 0.0 || i.length <= 0.0 || !i.length.is_finite() {
        return Err("Vazão de projeto e comprimento devem ser maiores que zero.".into());
    }
    if !(i.pressure > 0.0 && i.drop > 0.0 && i.drop < i.pressure) {
        return Err("Informe 0 < perda admissível < pressão de regime.".into());
    }
    diameter_mm(flow, i.length, i.pressure, i.drop)?;
    for key in counts.keys() {
        if fitting(key).is_none() {
            return Err(format!("Singularidade desconhecida: {key}."));
        }
    }
    for (nominal, internal) in PIPES {
        let Ok(leq) = equivalent_length_m(nominal, counts) else { continue };
        let required = diameter_mm(flow, i.length + leq, i.pressure, i.drop)?;
        if required <= internal {
            return Ok(RunResult {
                flow_m3h: flow,
                length_m: i.length,
                equivalent_m: leq,
                total_m: i.length + leq,
                diameter_mm: required,
                nominal,
                internal_mm: internal,
                actual_drop: pressure_drop(flow, i.length + leq, i.pressure, internal)?,
            });
        }
    }
    Err("Nenhum tubo com dados disponíveis no material atende. Reveja os parâmetros ou complemente o catálogo técnico.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(v: &[(&str, u32)]) -> BTreeMap<String, u32> {
        v.iter().map(|(k, n)| (k.to_string(), *n)).collect()
    }

    #[test]
    fn equation_matches_the_python_version() {
        assert!((diameter_mm(480.0, 300.0, 9.0, 0.3).unwrap() - 70.0535578353906).abs() < 1e-9);
        assert!((pressure_drop(480.0, 300.0, 9.0, 77.9).unwrap() - 0.17643508483979803).abs() < 1e-12);
        assert_eq!(diameter_mm(0.0, 10.0, 9.0, 0.3).unwrap(), 0.0);
        assert!(diameter_mm(10.0, 10.0, 0.0, 0.3).is_err());
    }

    #[test]
    fn trunk_example_selects_three_inches() {
        let i = RunInputs { base: 300.0, expansion: 60.0, length: 300.0, pressure: 9.0, drop: 0.3 };
        let c = counts(&[("tee_branch_threaded", 10), ("tee_run_threaded", 5), ("gate_valve_threaded", 7), ("bend_90_long_threaded", 6)]);
        let r = calculate_run(&i, &c).unwrap();
        assert_eq!(r.nominal, "3");
        assert!((r.flow_m3h - 480.0).abs() < 1e-9);
        assert!((r.equivalent_m - 81.76).abs() < 1e-9);
        assert!((r.diameter_mm - 73.51298036894065).abs() < 1e-9);
        assert!((r.actual_drop - 0.22451952662813784).abs() < 1e-12);
    }

    #[test]
    fn branch_example_selects_three_quarters() {
        let i = RunInputs { base: 30.0, expansion: 60.0, length: 11.0, pressure: 9.0, drop: 0.3 };
        let c = counts(&[("tee_branch_threaded", 3), ("gate_valve_threaded", 1), ("bend_90_long_threaded", 1), ("elbow_90_threaded", 1)]);
        let r = calculate_run(&i, &c).unwrap();
        assert_eq!(r.nominal, "3/4");
        assert!((r.equivalent_m - 7.04).abs() < 1e-9);
        assert!((r.diameter_mm - 17.031513869907062).abs() < 1e-9);
    }

    #[test]
    fn missing_table_cells_are_skipped_not_zero() {
        // Válvula gaveta flangeada não tem dado até 1 1/2": o menor tubo possível passa a ser o de 2".
        let i = RunInputs { base: 1.0, expansion: 0.0, length: 1.0, pressure: 9.0, drop: 0.3 };
        let r = calculate_run(&i, &counts(&[("gate_valve_flanged", 1)])).unwrap();
        assert_eq!(r.nominal, "2");
        assert!(equivalent_length_m("1", &counts(&[("gate_valve_flanged", 1)])).is_err());
    }

    #[test]
    fn invalid_pressures_are_refused() {
        let i = RunInputs { base: 10.0, expansion: 0.0, length: 10.0, pressure: 1.0, drop: 2.0 };
        assert!(calculate_run(&i, &BTreeMap::new()).is_err());
    }
}
