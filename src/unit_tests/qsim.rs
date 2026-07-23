use super::*;
use num_complex::Complex64;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_4};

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

#[test]
fn lowers_all_supported_gates() {
    let parsed = circuit_from_qsim_str(
        "2\n\
         0 h 10\n\
         1 t 20\n\
         2 x_1_2 10\n\
         3 y_1_2 20\n\
         4 hz_1_2 10\n\
         5 rz(-0.25) 20\n\
         6 fsim(0.1, 0.3) 10 20\n\
         7 cx 10 20\n\
         8 cz 20 10\n",
    )
    .unwrap();

    assert_eq!(parsed.source.qubit_labels, vec![10, 20]);
    assert_eq!(parsed.source.gate_count, 9);
    assert_eq!(parsed.source.max_cycle, 8);

    let positioned: Vec<_> = parsed
        .circuit
        .elements
        .iter()
        .map(|element| match element {
            crate::circuit::CircuitElement::Gate(gate) => gate,
            other => panic!("expected gate, got {other:?}"),
        })
        .collect();
    assert!(matches!(positioned[0].gate, Gate::H));
    assert!(matches!(positioned[1].gate, Gate::T));
    assert!(matches!(positioned[2].gate, Gate::SqrtX));
    assert!(matches!(positioned[3].gate, Gate::SqrtY));
    assert!(matches!(positioned[4].gate, Gate::SqrtW));
    assert!(matches!(positioned[5].gate, Gate::Rz(value) if value == -0.25));
    assert!(matches!(positioned[6].gate, Gate::FSim(theta, phi) if theta == 0.1 && phi == 0.3));
    assert!(matches!(positioned[7].gate, Gate::X));
    assert!(matches!(positioned[8].gate, Gate::Z));

    assert_eq!(positioned[0].target_locs, vec![0]);
    assert_eq!(positioned[1].target_locs, vec![1]);
    assert_eq!(positioned[5].target_locs, vec![1]);
    assert_eq!(positioned[6].target_locs, vec![0, 1]);
    assert_eq!(positioned[7].control_locs, vec![0]);
    assert_eq!(positioned[7].target_locs, vec![1]);
    assert_eq!(positioned[8].control_locs, vec![1]);
    assert_eq!(positioned[8].target_locs, vec![0]);
}

#[test]
fn qsim_gate_matrices_match_golden_formulas() {
    let i = Complex64::new(0.0, 1.0);
    let zero = Complex64::new(0.0, 0.0);
    let one = Complex64::new(1.0, 0.0);
    let f = Complex64::new(0.5, 0.5);
    let sqrt_w_01 = Complex64::new(-0.5, -0.5);
    let sqrt_w_10 = Complex64::new(0.5, -0.5);
    let theta = -0.25_f64;
    let fsim_theta = 0.1_f64;
    let fsim_phi = 0.3_f64;

    let cases = vec![
        (
            "1\n0 h 7\n",
            vec![
                Complex64::new(FRAC_1_SQRT_2, 0.0),
                Complex64::new(FRAC_1_SQRT_2, 0.0),
                Complex64::new(FRAC_1_SQRT_2, 0.0),
                Complex64::new(-FRAC_1_SQRT_2, 0.0),
            ],
        ),
        (
            "1\n0 t 7\n",
            vec![one, zero, zero, Complex64::from_polar(1.0, FRAC_PI_4)],
        ),
        ("1\n0 x_1_2 7\n", vec![f, f * -i, f * -i, f]),
        ("1\n0 y_1_2 7\n", vec![f, -f, f, f]),
        (
            "1\n0 hz_1_2 7\n",
            vec![
                Complex64::new(FRAC_1_SQRT_2, 0.0),
                sqrt_w_01,
                sqrt_w_10,
                Complex64::new(FRAC_1_SQRT_2, 0.0),
            ],
        ),
        (
            "1\n0 rz(-0.25) 7\n",
            vec![
                Complex64::from_polar(1.0, -theta / 2.0),
                zero,
                zero,
                Complex64::from_polar(1.0, theta / 2.0),
            ],
        ),
        (
            "2\n0 fsim(0.1, 0.3) 7 11\n",
            vec![
                one,
                zero,
                zero,
                zero,
                zero,
                Complex64::new(fsim_theta.cos(), 0.0),
                Complex64::new(0.0, -fsim_theta.sin()),
                zero,
                zero,
                Complex64::new(0.0, -fsim_theta.sin()),
                Complex64::new(fsim_theta.cos(), 0.0),
                zero,
                zero,
                zero,
                zero,
                Complex64::from_polar(1.0, -fsim_phi),
            ],
        ),
    ];

    for (input, expected) in cases {
        let parsed = circuit_from_qsim_str(input).unwrap();
        let crate::circuit::CircuitElement::Gate(positioned) = &parsed.circuit.elements[0] else {
            panic!("expected a gate");
        };
        let actual = positioned.gate.matrix();
        assert_eq!(actual.len(), expected.len());
        for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
            assert!(
                (*actual - *expected).norm() <= 1e-14,
                "matrix mismatch at flat index {index}: got {actual:?}, expected {expected:?}"
            );
        }
    }
}

#[test]
fn qsim_controlled_gates_match_all_basis_actions() {
    let zero = Complex64::new(0.0, 0.0);
    let one = Complex64::new(1.0, 0.0);
    let cx = circuit_from_qsim_str("2\n0 cx 0 1\n").unwrap().circuit;
    let cz = circuit_from_qsim_str("2\n0 cz 0 1\n").unwrap().circuit;

    for basis in 0..4 {
        let mut input = vec![zero; 4];
        input[basis] = one;

        let cx_result =
            crate::apply::apply(&cx, &crate::register::ArrayReg::from_vec(2, input.clone()));
        let cx_expected = match basis {
            2 => 3,
            3 => 2,
            unchanged => unchanged,
        };
        for (index, amplitude) in cx_result.state_vec().iter().enumerate() {
            assert_eq!(*amplitude, if index == cx_expected { one } else { zero });
        }

        let cz_result = crate::apply::apply(&cz, &crate::register::ArrayReg::from_vec(2, input));
        for (index, amplitude) in cz_result.state_vec().iter().enumerate() {
            let expected = if index == basis {
                if basis == 3 { -one } else { one }
            } else {
                zero
            };
            assert_eq!(*amplitude, expected);
        }
    }
}

#[test]
fn rejects_invalid_qsim_inputs_with_line_context() {
    let cases = vec![
        ("", QsimError::MissingHeader),
        (
            "nope\n",
            QsimError::InvalidHeader {
                text: "nope".to_string(),
            },
        ),
        (
            "1\n0 unknown 0\n",
            QsimError::UnknownGate {
                line: 2,
                name: "unknown".to_string(),
            },
        ),
        (
            "1\n1 h 0\n0 h 0\n",
            QsimError::NonMonotonicCycle {
                line: 3,
                previous: 1,
                current: 0,
            },
        ),
        (
            "1\n0 rz(0.1 0\n",
            QsimError::MalformedGate {
                line: 2,
                text: "0 rz(0.1 0".to_string(),
            },
        ),
        (
            "1\n0 h 0 1\n",
            QsimError::WrongArity {
                line: 2,
                name: "h".to_string(),
                expected: 1,
                actual: 2,
            },
        ),
        (
            "1\n0 rz(0.1,0.2) 0\n",
            QsimError::MalformedGate {
                line: 2,
                text: "0 rz(0.1,0.2) 0".to_string(),
            },
        ),
        (
            "2\n0 fsim(0.1) 0 1\n",
            QsimError::MalformedGate {
                line: 2,
                text: "0 fsim(0.1) 0 1".to_string(),
            },
        ),
        (
            "1\n0 rz(wat) 0\n",
            QsimError::InvalidAngle {
                line: 2,
                text: "wat".to_string(),
            },
        ),
        (
            "1\n0 rz(NaN) 0\n",
            QsimError::NonFiniteAngle {
                line: 2,
                text: "NaN".to_string(),
            },
        ),
        (
            "1\n0 rz(inf) 0\n",
            QsimError::NonFiniteAngle {
                line: 2,
                text: "inf".to_string(),
            },
        ),
        (
            "1\n0 rz(-inf) 0\n",
            QsimError::NonFiniteAngle {
                line: 2,
                text: "-inf".to_string(),
            },
        ),
        (
            "1\n0 h qubit\n",
            QsimError::InvalidQubit {
                line: 2,
                text: "qubit".to_string(),
            },
        ),
        (
            "1\n0 fsim(0.1,0.2) 7 7\n",
            QsimError::DuplicateGateQubit { line: 2, qubit: 7 },
        ),
        (
            "2\n0 h 7\n",
            QsimError::HeaderQubitMismatch {
                header: 2,
                distinct: 1,
            },
        ),
        ("1\n\n", QsimError::EmptyGateLine { line: 2 }),
        (
            "1\ncycle h 0\n",
            QsimError::InvalidCycle {
                line: 2,
                text: "cycle".to_string(),
            },
        ),
    ];

    for (input, expected) in cases {
        assert_eq!(
            circuit_from_qsim_str(input).unwrap_err(),
            expected,
            "unexpected result for {input:?}"
        );
    }
}
