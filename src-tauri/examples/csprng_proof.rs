use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    println!("===== CSPRNG Proof =====");

    let mut key_a = [0u8; 32];
    let mut key_b = [0u8; 32];

    getrandom::fill(&mut key_a)?;
    println!("PASS: First 256-bit buffer generated.");

    getrandom::fill(&mut key_b)?;
    println!("PASS: Second 256-bit buffer generated.");

    if key_a == key_b {
        return Err(std::io::Error::other("Two consecutive random buffers were identical.").into());
    }

    println!("PASS: Independent random buffers differ.");

    key_a.fill(0);
    key_b.fill(0);

    println!("CSPRNG PROOF: ALL TESTS PASSED");

    Ok(())
}
