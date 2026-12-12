# Security Input — platform-neutral contract (v1)

Security Input is independent of OAuth. It describes an input operation, not a login protocol. Passwords, access codes and API keys can be entered through an approved secure field. A platform adapter must not assume that opening a field authorizes reading any credential store.

## Supported mode: operator-mediated

The operator enters the value directly in the approved target or uses the OS/browser password manager. Agent and Action traffic carries metadata only. An adapter may focus a single empty, visible, enabled secure field. It must not submit, inspect or return the entered value.

A request is scoped to the currently owned platform session. The platform adapter resolves the target anew. The target contains:

- iOS: exact App bundle ID and unique accessibility identifier of a native SecureTextField.
- Web: exact HTTPS origin, exact path, and unique selector for an input of type password in the current owned tab.

The adapter rejects changed target identity, ambiguous or unavailable fields, extraneous value/path/provider arguments, and read-only session mutation. It does not treat an arbitrary identifier, path, or Agent assertion as authority to obtain credentials.

Return a minimal result:

    {"version":1,"status":"user_input_required","filled":false}

This is successful preparation, not successful filling. The operator confirms completion before the caller continues; login/submit is a separate action. No automatic retries after uncertain input mutations. Never inspect screenshots or field values during operator entry.

A platform may report a subsequent verified completion only after a supported, authorized input flow supplies positive evidence; absence of a prompt or a successful focus is not evidence. No generic automatic credential redemption endpoint is enabled by this contract.

## Future authorized provider mode

A separately reviewed, trusted provider may issue a scoped, expiring, one-use authorization for an explicitly consented target. That provider—not the Agent—must authenticate the operator and determine which credential can be used. A preparation receipt or a client-generated request ID is not such an authorization. No secret store lookup, generic credential-file read, or raw secret RPC is authorized by this specification. An unsupported provider must fail closed.

Existing WebHelm OAuth v1 secure_fill remains a specialized, compatibility-only input capability; its grants cannot be repurposed as generic input authorization. The new operator-mediated mode neither depends on nor changes that flow.

## Implementations

- iPhoneHelm: helpers.prepareSecureInput({identifier}) (secureFill is a compatibility alias with the same explicit incomplete receipt).
- WebHelm: helpers.prepare_secure_input({origin,path,selector}) in an owned tab.

The implementations return the same status shape. Automated provider mode is intentionally not implemented; deployment requires its own security review and authorized provider interface.
