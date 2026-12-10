# Security policy

## Reporting a vulnerability

Do not open a public issue. Use GitHub's **Report a vulnerability**
(private security advisory):
<https://github.com/YounghyeonPark/fabtwin/security/advisories/new>.
We aim to acknowledge within 3 working days.

## Scope that matters most

- `fabtwin-connect` adapters, which talk to MES and equipment networks.
- Anything that parses untrusted files (`fabtwin-ingest`: DWG, IFC, images).
- Accidental disclosure of fab data: if you find customer or production data
  in this repository or its history, report it privately so it can be purged.

## Supported versions

Only the latest minor release receives fixes while the project is 0.x.
