# Bitemporal World State
`valid_time` answers when a fact is true in the modeled world. `system_time` answers when the platform learned/accepted that fact. Historical queries always carry `valid_at` and `known_at`. Corrections close the previous open system interval and insert a new immutable revision in one transaction.
