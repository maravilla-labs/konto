import type { BookingChoice, UnrecordedBooking } from '@/types/expense-books';

/**
 * What is filled in for a booking before the person changes it. A payment is
 * suggested only when there is exactly one, and never for two purchases.
 */
export function proposedChoice(b: UnrecordedBooking, taken: Set<string>): BookingChoice {
  const choice: BookingChoice = { entry_id: b.entry_id, contact_id: b.contact_id };
  if (b.payment === 'direct') return choice;
  if (b.payments.length === 1 && !taken.has(b.payments[0].entry_id)) {
    taken.add(b.payments[0].entry_id);
    return { ...choice, status: 'paid', payment_entry_id: b.payments[0].entry_id };
  }
  if (b.payments.length === 0) return { ...choice, status: b.can_be_open ? 'open' : 'paid' };
  return choice;
}

/** A supplier debt needs an answer: paid or open. */
export function undecided(b: UnrecordedBooking, c: BookingChoice): boolean {
  return b.payment === 'payable' && !c.status;
}

/** Puts values into the `{name}` places of a message. */
export function fill(message: string, values: Record<string, string | number>): string {
  return Object.entries(values).reduce((text, [key, value]) => text.replace(`{${key}}`, String(value)), message);
}
