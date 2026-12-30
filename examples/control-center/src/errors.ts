export function describe(error: unknown): string {
  if (error && typeof error === "object" && "code" in error && "message" in error &&
      typeof error.code === "string" && typeof error.message === "string") {
    return error.message + "（" + error.code + "）"
  }
  return "操作未完成，请重试。"
}
