// Names shared with the editor's Rust side; a typo here is a command that never resolves.

/** Each value is the name of a `#[tauri::command]` function in src-tauri/src/commands/. */
export const IPC_COMMANDS = {
  getAppInfo: 'get_app_info_command',
} as const

export type IpcCommand = (typeof IPC_COMMANDS)[keyof typeof IPC_COMMANDS]

/** Used when a command fails with something that is not the Rust side's error shape. */
export const UNKNOWN_ERROR_CODE = 'unknown'
