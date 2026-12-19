use super::{Fault, Result};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305 as Cipher, XNonce,
    aead::{Aead, Payload},
};
use zeroize::Zeroizing;

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Fault::Unavailable)?;
    Ok(bytes)
}

pub fn seal(key: &[u8], context: &str, plain: &[u8]) -> Result<Vec<u8>> {
    let nonce = random::<24>()?;
    let mut result = nonce.to_vec();
    let cipher = Cipher::new_from_slice(key).map_err(|_| Fault::Unavailable)?;
    result.extend(
        cipher
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plain,
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| Fault::Unavailable)?,
    );
    Ok(result)
}

pub fn open(key: &[u8], context: &str, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let (nonce, msg) = blob.split_at_checked(24).ok_or(Fault::Unavailable)?;
    let nonce: [u8; 24] = nonce.try_into().map_err(|_| Fault::Unavailable)?;
    Cipher::new_from_slice(key)
        .map_err(|_| Fault::Unavailable)?
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg,
                aad: context.as_bytes(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| Fault::Unavailable)
}

pub fn encrypt(root: &[u8], context: &str, value: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let key = Zeroizing::new(random::<32>()?);
    Ok((
        seal(key.as_ref(), context, value)?,
        seal(root, &format!("wrap:{context}"), key.as_ref())?,
    ))
}

pub fn decrypt(
    root: &[u8],
    context: &str,
    sealed: &[u8],
    wrapped: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    let key = open(root, &format!("wrap:{context}"), wrapped)?;
    open(&key, context, sealed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn envelope_is_bound_to_record_and_version() {
        let key = [3; 32];
        let (mut sealed, wrapped) = encrypt(&key, "record:1", b"sample").unwrap();
        assert_eq!(
            &**decrypt(&key, "record:1", &sealed, &wrapped).unwrap(),
            b"sample"
        );
        assert!(decrypt(&key, "record:2", &sealed, &wrapped).is_err());
        assert!(decrypt(&[4; 32], "record:1", &sealed, &wrapped).is_err());
        assert!(decrypt(&key, "record:1", &sealed, &wrapped[..10]).is_err());
        sealed[25] ^= 1;
        assert!(decrypt(&key, "record:1", &sealed, &wrapped).is_err());
    }
}
