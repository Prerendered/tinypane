# features/api

The Local API (glossary: Local API, Token, Push).

- The HTTP server on 127.0.0.1, its guards (Host, Origin, token, size and rate
  limits) and thin handlers that validate input and send the engine a message.
- No route can answer a permission prompt, install or start the helper, read the
  token, or run code outside the component host.
- Not here: business rules. A handler that needs more than validation and one engine
  message is doing another feature's job.
