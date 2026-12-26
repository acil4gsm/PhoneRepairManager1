export interface SupplierBillableReceiptLine {
  purchase_receipt_line_id: string
  receipt_number: string
  purchase_order_line_id: string
  sku_snapshot: string
  name_snapshot: string
  received_quantity: number
  invoiced_quantity: number
  returned_quantity: number
  remaining_quantity: number
  unit_cost_minor: number
}

export interface SupplierBillReceiptSelectionLine {
  purchase_receipt_line_id: string
  invoiced_quantity: number
}

export interface SupplierBillReceiptSelection {
  lines: SupplierBillReceiptSelectionLine[]
  totalMinor: number
}

export function calculateSupplierBillReceiptLineTotal(
  line: SupplierBillableReceiptLine,
  rawQuantity: string,
): number | null {
  const quantity = rawQuantity.trim() === '' ? 0 : Number(rawQuantity)
  if (
    !Number.isSafeInteger(quantity)
    || quantity < 0
    || !Number.isSafeInteger(line.received_quantity)
    || line.received_quantity < 0
    || !Number.isSafeInteger(line.invoiced_quantity)
    || line.invoiced_quantity < 0
    || !Number.isSafeInteger(line.returned_quantity)
    || line.returned_quantity < 0
    || !Number.isSafeInteger(line.remaining_quantity)
    || line.remaining_quantity < 0
    || line.invoiced_quantity + line.returned_quantity > line.received_quantity
    || line.remaining_quantity !== line.received_quantity - line.invoiced_quantity - line.returned_quantity
    || quantity > line.remaining_quantity
    || !Number.isSafeInteger(line.unit_cost_minor)
    || line.unit_cost_minor <= 0
  ) return null

  const total = quantity * line.unit_cost_minor
  return Number.isSafeInteger(total) && total >= 0 ? total : null
}

/**
 * Derives a safe invoice selection from receipt-backed source data and raw
 * quantity inputs. Returns null if any selected quantity or arithmetic is invalid.
 */
export function calculateSupplierBillReceiptSelection(
  receiptLines: SupplierBillableReceiptLine[],
  rawQuantities: Record<string, string>,
): SupplierBillReceiptSelection | null {
  const seen = new Set<string>()
  const selectedLines: SupplierBillReceiptSelectionLine[] = []
  let totalMinor = 0

  for (const line of receiptLines) {
    const id = line.purchase_receipt_line_id
    if (!id || seen.has(id)) return null
    seen.add(id)

    if (
      !Number.isSafeInteger(line.received_quantity)
      || line.received_quantity < 0
      || !Number.isSafeInteger(line.invoiced_quantity)
      || line.invoiced_quantity < 0
      || !Number.isSafeInteger(line.returned_quantity)
      || line.returned_quantity < 0
      || !Number.isSafeInteger(line.remaining_quantity)
      || line.remaining_quantity < 0
      || line.invoiced_quantity + line.returned_quantity > line.received_quantity
      || line.remaining_quantity !== line.received_quantity - line.invoiced_quantity - line.returned_quantity
      || !Number.isSafeInteger(line.unit_cost_minor)
      || line.unit_cost_minor <= 0
    ) return null

    const raw = rawQuantities[id] ?? ''
    const quantity = raw.trim() === '' ? 0 : Number(raw)
    if (!Number.isSafeInteger(quantity) || quantity < 0 || quantity > line.remaining_quantity) {
      return null
    }
    if (quantity === 0) continue

    const lineTotal = quantity * line.unit_cost_minor
    if (!Number.isSafeInteger(lineTotal) || lineTotal <= 0) return null
    totalMinor += lineTotal
    if (!Number.isSafeInteger(totalMinor)) return null

    selectedLines.push({ purchase_receipt_line_id: id, invoiced_quantity: quantity })
  }

  return { lines: selectedLines, totalMinor }
}
