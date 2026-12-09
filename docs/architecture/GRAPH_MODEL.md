# Graph Model

The product keeps logically separate graph projections even when they share one physical store: World Graph (entities/relations), Event Graph, Evidence Graph, Knowledge Graph, Provenance Graph and Evolution Graph. Tenant and classification boundaries apply to every projection. Graph traversal never bypasses source ACLs.
