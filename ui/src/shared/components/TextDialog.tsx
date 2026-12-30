// A dialog that asks for one piece of text and sends it: the moderators'
// message to everybody, a channel's topic.

import { useId, useState } from "react";
import { Button } from "../../design-system/Button";
import { Modal } from "../../design-system/Modal";
import { useTranslation } from "../../i18n/useTranslation";
import "./text-dialog.css";

interface TextDialogProps {
  title: string;
  /** What happens to the text, under the title. */
  hint?: string;
  /** What the field is called. */
  label: string;
  initialValue?: string;
  submitLabel: string;
  /** The most characters it takes; a longer text can be cut but not sent. */
  limit?: number;
  /** Whether an empty text can be sent, where that takes the old one away. */
  allowEmpty?: boolean;
  /** Text without line breaks: Enter sends it. */
  singleLine?: boolean;
  onSubmit: (text: string) => void;
  onClose: () => void;
}

export function TextDialog({
  title,
  hint,
  label,
  initialValue = "",
  submitLabel,
  limit,
  allowEmpty = false,
  singleLine = false,
  onSubmit,
  onClose,
}: TextDialogProps) {
  const { t } = useTranslation();
  const field = useId();
  const [text, setText] = useState(initialValue);
  const trimmed = text.trim();
  const length = Array.from(trimmed).length;
  const tooLong = limit !== undefined && length > limit;
  const sendable = !tooLong && (allowEmpty || trimmed !== "");

  const submit = () => {
    if (!sendable) return;
    onSubmit(trimmed);
    onClose();
  };

  return (
    <Modal className="text-dialog" ariaLabel={title} onClose={onClose}>
      <h2>{title}</h2>
      {hint && <p className="muted">{hint}</p>}
      <form onSubmit={(event) => { event.preventDefault(); submit(); }}>
        <label htmlFor={field}>{label}</label>
        <textarea
          id={field}
          value={text}
          rows={singleLine ? 3 : 5}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            // Enter that ends an input method's composition is not an answer.
            if (!singleLine || event.key !== "Enter" || event.nativeEvent.isComposing) return;
            event.preventDefault();
            submit();
          }}
        />
        <div className="text-dialog-footer">
          {limit !== undefined && (
            <span className={tooLong ? "is-over" : "muted"}>{length} / {limit}</span>
          )}
          <div className="text-dialog-actions">
            <Button onClick={onClose}>{t("common.cancel")}</Button>
            <Button type="submit" variant="primary" disabled={!sendable}>{submitLabel}</Button>
          </div>
        </div>
      </form>
    </Modal>
  );
}
