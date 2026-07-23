use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::circuit::{Circuit, CircuitError, control, put};
use crate::gate::Gate;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QsimSource {
    pub header_num_qubits: usize,
    pub qubit_labels: Vec<usize>,
    pub max_cycle: usize,
    pub gate_count: usize,
}

#[derive(Debug, Clone)]
pub struct ParsedQsimCircuit {
    pub circuit: Circuit,
    pub source: QsimSource,
}

#[derive(Debug, Clone, PartialEq)]
pub enum QsimError {
    MissingHeader,
    InvalidHeader {
        text: String,
    },
    EmptyGateLine {
        line: usize,
    },
    InvalidCycle {
        line: usize,
        text: String,
    },
    NonMonotonicCycle {
        line: usize,
        previous: usize,
        current: usize,
    },
    MalformedGate {
        line: usize,
        text: String,
    },
    UnknownGate {
        line: usize,
        name: String,
    },
    WrongArity {
        line: usize,
        name: String,
        expected: usize,
        actual: usize,
    },
    InvalidAngle {
        line: usize,
        text: String,
    },
    NonFiniteAngle {
        line: usize,
        text: String,
    },
    InvalidQubit {
        line: usize,
        text: String,
    },
    DuplicateGateQubit {
        line: usize,
        qubit: usize,
    },
    HeaderQubitMismatch {
        header: usize,
        distinct: usize,
    },
    Io {
        path: PathBuf,
        message: String,
    },
    Circuit(CircuitError),
}

impl fmt::Display for QsimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHeader => write!(f, "qsim input is missing its qubit-count header"),
            Self::InvalidHeader { text } => {
                write!(f, "invalid qsim qubit-count header: {text:?}")
            }
            Self::EmptyGateLine { line } => write!(f, "empty qsim gate line at line {line}"),
            Self::InvalidCycle { line, text } => {
                write!(f, "invalid qsim cycle {text:?} at line {line}")
            }
            Self::NonMonotonicCycle {
                line,
                previous,
                current,
            } => write!(
                f,
                "qsim cycle decreases at line {line}: previous {previous}, current {current}"
            ),
            Self::MalformedGate { line, text } => {
                write!(f, "malformed qsim gate at line {line}: {text:?}")
            }
            Self::UnknownGate { line, name } => {
                write!(f, "unknown qsim gate {name:?} at line {line}")
            }
            Self::WrongArity {
                line,
                name,
                expected,
                actual,
            } => write!(
                f,
                "qsim gate {name:?} at line {line} expects {expected} qubits, got {actual}"
            ),
            Self::InvalidAngle { line, text } => {
                write!(f, "invalid qsim angle {text:?} at line {line}")
            }
            Self::NonFiniteAngle { line, text } => {
                write!(f, "non-finite qsim angle {text:?} at line {line}")
            }
            Self::InvalidQubit { line, text } => {
                write!(f, "invalid qsim qubit {text:?} at line {line}")
            }
            Self::DuplicateGateQubit { line, qubit } => {
                write!(f, "qsim gate at line {line} repeats qubit {qubit}")
            }
            Self::HeaderQubitMismatch { header, distinct } => write!(
                f,
                "qsim header declares {header} qubits but gate lines use {distinct} distinct labels"
            ),
            Self::Io { path, message } => {
                write!(f, "failed to read qsim file {}: {message}", path.display())
            }
            Self::Circuit(error) => write!(f, "invalid lowered qsim circuit: {error}"),
        }
    }
}

impl std::error::Error for QsimError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Circuit(error) => Some(error),
            _ => None,
        }
    }
}

impl From<CircuitError> for QsimError {
    fn from(value: CircuitError) -> Self {
        Self::Circuit(value)
    }
}

#[derive(Debug, Clone)]
struct SourceGate {
    line: usize,
    cycle: usize,
    name: String,
    angles: Vec<f64>,
    source_qubits: Vec<usize>,
}

pub fn circuit_from_qsim_str(input: &str) -> Result<ParsedQsimCircuit, QsimError> {
    let mut lines = input.lines();
    let header_text = lines.next().ok_or(QsimError::MissingHeader)?.trim();
    let header_num_qubits = header_text
        .parse::<usize>()
        .map_err(|_| QsimError::InvalidHeader {
            text: header_text.to_string(),
        })?;

    let mut gates = Vec::new();
    let mut labels = BTreeSet::new();
    let mut previous_cycle = None;
    for (offset, raw_line) in lines.enumerate() {
        let line = offset + 2;
        let text = raw_line.trim();
        if text.is_empty() {
            return Err(QsimError::EmptyGateLine { line });
        }
        let gate = parse_source_gate(line, text, previous_cycle)?;
        previous_cycle = Some(gate.cycle);
        labels.extend(gate.source_qubits.iter().copied());
        gates.push(gate);
    }

    if labels.len() != header_num_qubits {
        return Err(QsimError::HeaderQubitMismatch {
            header: header_num_qubits,
            distinct: labels.len(),
        });
    }

    let qubit_labels: Vec<_> = labels.into_iter().collect();
    let dense_labels: BTreeMap<_, _> = qubit_labels
        .iter()
        .copied()
        .enumerate()
        .map(|(dense, source)| (source, dense))
        .collect();
    let elements = gates
        .iter()
        .map(|gate| lower_gate(gate, &dense_labels))
        .collect::<Result<Vec<_>, _>>()?;
    let circuit = Circuit::new(vec![2; header_num_qubits], elements)?;

    Ok(ParsedQsimCircuit {
        circuit,
        source: QsimSource {
            header_num_qubits,
            qubit_labels,
            max_cycle: gates.last().map_or(0, |gate| gate.cycle),
            gate_count: gates.len(),
        },
    })
}

pub fn circuit_from_qsim_file(path: impl AsRef<Path>) -> Result<ParsedQsimCircuit, QsimError> {
    let path = path.as_ref();
    let input = std::fs::read_to_string(path).map_err(|error| QsimError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    circuit_from_qsim_str(&input)
}

fn parse_source_gate(
    line: usize,
    text: &str,
    previous_cycle: Option<usize>,
) -> Result<SourceGate, QsimError> {
    let cycle_end = text
        .find(char::is_whitespace)
        .ok_or_else(|| QsimError::MalformedGate {
            line,
            text: text.to_string(),
        })?;
    let cycle_text = &text[..cycle_end];
    let cycle = cycle_text
        .parse::<usize>()
        .map_err(|_| QsimError::InvalidCycle {
            line,
            text: cycle_text.to_string(),
        })?;
    if let Some(previous) = previous_cycle
        && cycle < previous
    {
        return Err(QsimError::NonMonotonicCycle {
            line,
            previous,
            current: cycle,
        });
    }

    let invocation = text[cycle_end..].trim_start();
    if invocation.is_empty() {
        return Err(QsimError::MalformedGate {
            line,
            text: text.to_string(),
        });
    }

    let (name, angle_text, qubits_text) = if let Some(open) = invocation.find('(') {
        let name = invocation[..open].trim();
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return Err(QsimError::MalformedGate {
                line,
                text: text.to_string(),
            });
        }
        let after_open = &invocation[open + 1..];
        let close = after_open
            .find(')')
            .ok_or_else(|| QsimError::MalformedGate {
                line,
                text: text.to_string(),
            })?;
        let angle_text = &after_open[..close];
        let trailing = &after_open[close + 1..];
        if (!trailing.is_empty() && !trailing.chars().next().is_some_and(char::is_whitespace))
            || trailing.contains('(')
            || trailing.contains(')')
        {
            return Err(QsimError::MalformedGate {
                line,
                text: text.to_string(),
            });
        }
        (name, Some(angle_text), trailing.trim())
    } else {
        let gate_end = invocation
            .find(char::is_whitespace)
            .unwrap_or(invocation.len());
        let name = &invocation[..gate_end];
        let trailing = invocation[gate_end..].trim();
        if name.contains(')') || trailing.contains('(') || trailing.contains(')') {
            return Err(QsimError::MalformedGate {
                line,
                text: text.to_string(),
            });
        }
        (name, None, trailing)
    };

    let (expected_angles, expected_qubits) = match name {
        "h" | "t" | "x_1_2" | "y_1_2" | "hz_1_2" => (0, 1),
        "rz" => (1, 1),
        "fsim" => (2, 2),
        "cx" | "cz" => (0, 2),
        _ => {
            return Err(QsimError::UnknownGate {
                line,
                name: name.to_string(),
            });
        }
    };

    let raw_angles = match angle_text {
        Some(value) => value.split(',').map(str::trim).collect::<Vec<_>>(),
        None => Vec::new(),
    };
    if raw_angles.len() != expected_angles
        || (expected_angles == 0 && angle_text.is_some())
        || (expected_angles > 0 && angle_text.is_none())
        || raw_angles.iter().any(|value| value.is_empty())
    {
        return Err(QsimError::MalformedGate {
            line,
            text: text.to_string(),
        });
    }
    let angles = raw_angles
        .into_iter()
        .map(|value| {
            let angle = value.parse::<f64>().map_err(|_| QsimError::InvalidAngle {
                line,
                text: value.to_string(),
            })?;
            if !angle.is_finite() {
                return Err(QsimError::NonFiniteAngle {
                    line,
                    text: value.to_string(),
                });
            }
            Ok(angle)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let qubit_text: Vec<_> = qubits_text.split_whitespace().collect();
    if qubit_text.len() != expected_qubits {
        return Err(QsimError::WrongArity {
            line,
            name: name.to_string(),
            expected: expected_qubits,
            actual: qubit_text.len(),
        });
    }
    let source_qubits = qubit_text
        .iter()
        .map(|text| {
            text.parse::<usize>().map_err(|_| QsimError::InvalidQubit {
                line,
                text: (*text).to_string(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if expected_qubits == 2 && source_qubits[0] == source_qubits[1] {
        return Err(QsimError::DuplicateGateQubit {
            line,
            qubit: source_qubits[0],
        });
    }

    Ok(SourceGate {
        line,
        cycle,
        name: name.to_string(),
        angles,
        source_qubits,
    })
}

fn lower_gate(
    gate: &SourceGate,
    dense_labels: &BTreeMap<usize, usize>,
) -> Result<crate::circuit::CircuitElement, QsimError> {
    let dense: Vec<_> = gate
        .source_qubits
        .iter()
        .map(|source| dense_labels[source])
        .collect();
    match gate.name.as_str() {
        "h" => Ok(put(vec![dense[0]], Gate::H)),
        "t" => Ok(put(vec![dense[0]], Gate::T)),
        "x_1_2" => Ok(put(vec![dense[0]], Gate::SqrtX)),
        "y_1_2" => Ok(put(vec![dense[0]], Gate::SqrtY)),
        "hz_1_2" => Ok(put(vec![dense[0]], Gate::SqrtW)),
        "rz" => Ok(put(vec![dense[0]], Gate::Rz(gate.angles[0]))),
        "fsim" => Ok(put(
            vec![dense[0], dense[1]],
            Gate::FSim(gate.angles[0], gate.angles[1]),
        )),
        "cx" => Ok(control(vec![dense[0]], vec![dense[1]], Gate::X)),
        "cz" => Ok(control(vec![dense[0]], vec![dense[1]], Gate::Z)),
        _ => Err(QsimError::UnknownGate {
            line: gate.line,
            name: gate.name.clone(),
        }),
    }
}

#[cfg(test)]
#[path = "unit_tests/qsim.rs"]
mod tests;
