//! Storage that speaks S3's protocol. Runs against the server that
//! `CONTENTERA_TEST_S3` names, for example MinIO or `moto_server`, with a
//! bucket `backups`; without it there is nothing to test.

use contentera_connect::backup::place::{S3, s3};
use object_store::{Error, ObjectStoreExt, buffered::BufWriter, path::Path};
use tokio::io::AsyncWriteExt;

#[tokio::test]
async fn files_go_to_the_bucket_and_come_back() {
    let Ok(endpoint) = std::env::var("CONTENTERA_TEST_S3") else {
        eprintln!("CONTENTERA_TEST_S3 is not set");
        return;
    };
    let var = |name: &str| std::env::var(name).unwrap_or_else(|_| "testing123".into());
    let store = s3(&S3 {
        bucket: "backups".into(),
        prefix: "some/folder".into(),
        region: "us-east-1".into(),
        endpoint: Some(endpoint),
        access_key: var("CONTENTERA_TEST_S3_ACCESS_KEY"),
        secret_key: var("CONTENTERA_TEST_S3_SECRET_KEY"),
    })
    .unwrap()
    .store;

    // Large enough to be sent in several parts.
    let large: Vec<u8> = (0..25_000_000u32).map(|i| (i % 251) as u8).collect();
    let path = Path::from("a/large");
    let mut writer = BufWriter::new(store.clone(), path.clone());
    for piece in large.chunks(1_048_592) {
        writer.put(piece.to_vec().into()).await.unwrap();
    }
    writer.shutdown().await.unwrap();
    let back = store.get(&path).await.unwrap().bytes().await.unwrap();
    assert!(back == large);

    // One that was given up leaves nothing.
    let gone = Path::from("a/gone");
    let mut writer = BufWriter::new(store.clone(), gone.clone());
    writer.put(large.into()).await.unwrap();
    writer.abort().await.unwrap();
    for path in [&gone, &path] {
        if path == &gone {
            assert!(matches!(store.get(path).await, Err(Error::NotFound { .. })));
        }
        store.delete(path).await.unwrap();
        assert!(matches!(store.get(path).await, Err(Error::NotFound { .. })));
    }
}
