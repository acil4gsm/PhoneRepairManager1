export type WeekStartDay =
  | 'saturday'
  | 'sunday'
  | 'monday'
  | 'tuesday'
  | 'wednesday'
  | 'thursday'
  | 'friday'

export interface BusinessCalendarSettings {
  readonly weekStartDay: WeekStartDay
}

export const DEFAULT_BUSINESS_CALENDAR_SETTINGS: BusinessCalendarSettings =
  Object.freeze({
    weekStartDay: 'saturday',
  })

const SUNDAY_FIRST_ORDER: readonly WeekStartDay[] = [
  'sunday',
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
]

function assertValidDate(date: Date): void {
  if (Number.isNaN(date.getTime())) {
    throw new RangeError('A valid date is required.')
  }
}

export function getWeekdayOrder(
  weekStartDay: WeekStartDay,
): WeekStartDay[] {
  const startIndex = SUNDAY_FIRST_ORDER.indexOf(weekStartDay)

  if (startIndex === -1) {
    throw new RangeError('Invalid week start day.')
  }

  return [
    ...SUNDAY_FIRST_ORDER.slice(startIndex),
    ...SUNDAY_FIRST_ORDER.slice(0, startIndex),
  ]
}

export function getWeekdayLabels(
  locale: string,
  weekStartDay: WeekStartDay,
): string[] {
  const formatter = new Intl.DateTimeFormat(locale, {
    weekday: 'short',
    timeZone: 'UTC',
  })

  // 4 January 2026 is a Sunday.
  const sunday = new Date(Date.UTC(2026, 0, 4))

  return getWeekdayOrder(weekStartDay).map(day => {
    const dayIndex = SUNDAY_FIRST_ORDER.indexOf(day)
    const date = new Date(sunday)
    date.setUTCDate(date.getUTCDate() + dayIndex)

    return formatter.format(date)
  })
}

/**
 * Returns the local calendar date at the beginning of the week.
 * The returned Date is a new object and does not mutate the input.
 */
export function getWeekStartDate(
  date: Date,
  weekStartDay: WeekStartDay = DEFAULT_BUSINESS_CALENDAR_SETTINGS.weekStartDay,
): Date {
  assertValidDate(date)

  const startIndex = SUNDAY_FIRST_ORDER.indexOf(weekStartDay)

  if (startIndex === -1) {
    throw new RangeError('Invalid week start day.')
  }

  const result = new Date(date)
  const daysSinceWeekStart = (result.getDay() - startIndex + 7) % 7

  result.setHours(0, 0, 0, 0)
  result.setDate(result.getDate() - daysSinceWeekStart)

  return result
}

/**
 * Returns a half-open date range:
 * startDate is inclusive; endDateExclusive is exclusive.
 *
 * Using an exclusive end avoids fragile 23:59:59.999 boundaries
 * and supports calendar arithmetic across daylight-saving changes.
 */
export function getWeekDateRange(
  date: Date,
  weekStartDay: WeekStartDay = DEFAULT_BUSINESS_CALENDAR_SETTINGS.weekStartDay,
): {
  startDate: Date
  endDateExclusive: Date
} {
  const startDate = getWeekStartDate(date, weekStartDay)
  const endDateExclusive = new Date(startDate)

  endDateExclusive.setDate(endDateExclusive.getDate() + 7)

  return {
    startDate,
    endDateExclusive,
  }
}
