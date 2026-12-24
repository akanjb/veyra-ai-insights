import { useParams } from "@tanstack/react-router";

/** The id in the address of a detail page; `null` when it is not one. */
export function useRecordId(param: string): number | null {
  const params: Record<string, string | undefined> = useParams({ strict: false });
  return recordId(params[param]);
}

/** A stored record's id: a positive whole number in plain digits. */
export function recordId(text: string | undefined): number | null {
  if (text === undefined || !/^[1-9]\d*$/.test(text)) return null;
  const id = Number(text);
  return Number.isSafeInteger(id) ? id : null;
}
