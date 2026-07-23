use super::*;

#[test]
fn parses_one_qubit_circuit() {
    let parsed = circuit_from_qsim_str("1\n0 h 7\n").unwrap();
    assert_eq!(parsed.circuit.nbits, 1);
    assert_eq!(parsed.source.qubit_labels, vec![7]);
    assert_eq!(parsed.source.max_cycle, 0);
    assert_eq!(parsed.source.gate_count, 1);
}

#[test]
fn remaps_sparse_labels_in_sorted_order() {
    let parsed = circuit_from_qsim_str("5\n0 h 5\n1 cx 5 0\n2 h 3\n3 h 2\n4 h 1\n").unwrap();
    assert_eq!(parsed.source.qubit_labels, vec![0, 1, 2, 3, 5]);
    assert_eq!(parsed.circuit.nbits, 5);
    assert_eq!(parsed.source.max_cycle, 4);
    assert_eq!(parsed.source.gate_count, 5);
}
