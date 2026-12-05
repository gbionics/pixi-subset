# Third-party notices

The CLI conventions and `patches/reqwest_middleware_shim` follow
[pavelzw/pixi-diff](https://github.com/pavelzw/pixi-diff), commit
633b541cfcb0a181e025ccc4edc144887276d870, BSD-3-Clause, Copyright 2025
Pavel Zwerschke. Its copyright notice and license are retained in `LICENSE`.

`tests/fixtures/source.lock` is copied from
[prefix-dev/pixi](https://github.com/prefix-dev/pixi), tag v0.84.2, commit
98cc736a, `examples/pixi-build/recursive-run-dependencies/pixi.lock`.
Pixi is licensed under BSD-3-Clause. Its license is retained at
`tests/fixtures/PIXI_LICENSE`.

Project-owned code is Copyright (c) 2026 Generative Bionics S.R.L.
Original third-party notices above and in LICENSE remain in effect.
The install-as workflow follows prefix-dev/pixi v0.84.2 scripts/install.py;
the implementation here handles unset Cargo variables and Windows suffixes.
