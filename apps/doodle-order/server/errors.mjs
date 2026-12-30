/** A problem the person can act on; its message is shown to them. */
export class UserError extends Error {}
export const fail = message => { throw new UserError(message); };
