use libclankerd::EngineConfig;
use std::path::PathBuf;

#[test]
fn places_runtime_and_cache_beneath_state() {
    let path = PathBuf::from("/tmp/clankerd-scope");
    let config = EngineConfig::scoped(&path);
    assert_eq!(config.state_dir, path);
    assert_eq!(config.runtime_dir, path.join("runtime"));
    assert_eq!(config.cache_dir, Some(path.join("cache")));
}
