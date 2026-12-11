## Étape 2 — Déclarer le module dans `crates/earnest-svg/src/lib.rs`

Modifier **uniquement** le bloc `mod` (lignes 4-7). Remplacer :

```rust
mod charts;
mod diagram;
mod infographic;
pub mod xml;
```

par :

```rust
mod charts;
mod diagram;
mod infographic;
mod layout;
pub mod xml;
```

**Ne rien changer d'autre** dans `lib.rs`.

