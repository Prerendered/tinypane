# features/data_sources

Data a component may subscribe to (glossary: Data source, Sensor, Push).

- Schedules sampling, only for sources a component on the active page uses, and only
  as often as that component asked for.
- Sensor readings come through `platform` interfaces; a reading that is not
  available is reported as such, never guessed.
- Not here: network requests (`fetch`).
