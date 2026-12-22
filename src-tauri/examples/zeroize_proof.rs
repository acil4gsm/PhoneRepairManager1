use std::cell::Cell;
use std::rc::Rc;
use zeroize::{Zeroize, Zeroizing};

struct DropProbe(Rc<Cell<bool>>);

impl Zeroize for DropProbe {
    fn zeroize(&mut self) {
        self.0.set(true);
    }
}

fn main() {
    println!("===== ZEROIZE SECURITY PROOF =====");

    // Test 1: Fixed-size database key buffer.
    {
        let mut key = Zeroizing::new([0xA5u8; 32]);

        assert_eq!(key.len(), 32);
        assert!(key.iter().all(|byte| *byte == 0xA5));

        key.zeroize();

        assert!(key.iter().all(|byte| *byte == 0));

        println!("PASS: Fixed-size 256-bit buffer zeroized.");
    }

    // Test 2: Dynamically allocated secret.
    {
        let mut secret = Zeroizing::new(vec![0x5Au8; 32]);

        assert_eq!(secret.len(), 32);
        assert!(secret.iter().all(|byte| *byte == 0x5A));

        secret.zeroize();

        assert!(secret.iter().all(|byte| *byte == 0));

        println!("PASS: Dynamic Vec<u8> buffer zeroized.");
    }

    // Test 3: Verify automatic zeroization during Drop.
    {
        let drop_observed = Rc::new(Cell::new(false));

        {
            let _secret = Zeroizing::new(DropProbe(Rc::clone(&drop_observed)));

            assert!(!drop_observed.get());
        }

        assert!(drop_observed.get());

        println!("PASS: Automatic zeroization verified during Drop.");
    }

    println!("ZEROIZE PROOF: ALL TESTS PASSED");
}
