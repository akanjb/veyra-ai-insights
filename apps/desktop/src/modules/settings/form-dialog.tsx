import type { ReactNode } from "react";

import { FormActions, FormError, Modal } from "@/shared/ui";

/** A dialog holding one form: its fields, an explanation, the error and the actions. */
export function FormDialog({
  title,
  submit = "Save",
  note,
  error,
  busy,
  onSubmit,
  onClose,
  children,
}: {
  title: string;
  submit?: string;
  note: string;
  error: Error | null;
  busy: boolean;
  onSubmit: () => void;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <Modal
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={title}
      showTitle
    >
      <form
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
        className="grid gap-3 p-5"
      >
        {children}
        <p className="text-xs text-muted">{note}</p>
        <FormError error={error} />
        <FormActions busy={busy} submit={submit} onCancel={onClose} />
      </form>
    </Modal>
  );
}
