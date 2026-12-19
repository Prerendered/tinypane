// The error shape every failed editor operation carries.

/** `code` is stable and safe to branch on; `message` is for people. */
export type AppError = { code: string; message: string }
