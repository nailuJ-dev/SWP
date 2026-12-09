# Threat Model
Primary risks: cross-tenant leakage, data exfiltration, prompt/tool injection, malicious documents, compromised model/plugin, provenance tampering, replay gaps, Evolution sandbox escape, grader leakage, poisoned source data. Controls: tenant-scoped repositories, deny-by-default egress, typed tools, immutable provenance, signatures, sandboxing, private graders, human promotion gate.
