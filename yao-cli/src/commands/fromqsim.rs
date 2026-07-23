use crate::output::OutputConfig;
use anyhow::{Context, Result};
use std::io::Read;
use yao_rs::qsim::{circuit_from_qsim_file, circuit_from_qsim_str};

pub fn fromqsim(input: &str, out: &OutputConfig) -> Result<()> {
    let parsed = if input == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .context("Failed to read qsim circuit from stdin")?;
        circuit_from_qsim_str(&buf)
    } else {
        circuit_from_qsim_file(input)
    }
    .map_err(|error| anyhow::anyhow!("{error}"))?;

    let mut json_value: serde_json::Value =
        serde_json::from_str(&yao_rs::circuit_to_json(&parsed.circuit))?;
    json_value["source"] = serde_json::json!({
        "format": "qsim-text-v1",
        "header_num_qubits": parsed.source.header_num_qubits,
        "qubit_labels": parsed.source.qubit_labels,
        "max_cycle": parsed.source.max_cycle,
        "gate_count": parsed.source.gate_count,
    });

    out.emit(&format!("{}", parsed.circuit), &json_value)
}
