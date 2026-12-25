# xbrlkit-profiles

SEC profile pack DTOs for EDGAR validation, with the `sec/efm-77/opco` pack.

## Usage

```toml
[dependencies]
xbrlkit-profiles = "0.1.0-alpha.5"
```

`load_packaged_profile("sec/efm-77/opco")` returns the pack that ships with this
crate. `load_profile_from_workspace` and `load_profile_from_strs` load any other
pack. `ProfilePack::default()` has no rules.

See [xbrlkit](https://github.com/EffortlessMetrics/xbrlkit) for more.
