# features/fetch

Brokered network access (glossary: Fetch, Approved host).

- The only code in TinyPane that opens an outbound connection. A component never
  reaches the network itself.
- Checks the grant, resolves the name, refuses private and loopback addresses, pins
  the connection to the checked address, and follows a redirect only to an approved host.
- Not here: deciding grants (`permissions`).
