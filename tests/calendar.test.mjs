import test from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

import {
  DEFAULT_BUSINESS_CALENDAR_SETTINGS,
  getWeekdayOrder,
  getWeekdayLabels,
  getWeekStartDate,
  getWeekDateRange,
} from '../src/app/config/calendar.ts'

const SUNDAY_FIRST = [
  'sunday',
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
]

test('Saturday is the default business week start', () => {
  assert.equal(
    DEFAULT_BUSINESS_CALENDAR_SETTINGS.weekStartDay,
    'saturday',
  )
})

test('all seven weekdays produce correct cyclic ordering', () => {
  for (const [index, day] of SUNDAY_FIRST.entries()) {
    const expected = [
      ...SUNDAY_FIRST.slice(index),
      ...SUNDAY_FIRST.slice(0, index),
    ]

    assert.deepEqual(getWeekdayOrder(day), expected)
  }
})

test('weekday ordering returns a new array without mutating shared data', () => {
  const first = getWeekdayOrder('saturday')
  first.reverse()

  assert.deepEqual(
    getWeekdayOrder('saturday'),
    ['saturday', 'sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday'],
  )
})

test('weekday labels match their actual weekdays in supported locales', () => {
  const locales = ['en', 'ar', 'fr']

  for (const locale of locales) {
    const labels = getWeekdayLabels(locale, 'saturday')
    const formatter = new Intl.DateTimeFormat(locale, {
      weekday: 'short',
      timeZone: 'UTC',
    })

    const sunday = new Date(Date.UTC(2026, 0, 4))

    const expected = Array.from({ length: 7 }, (_, index) => {
      const date = new Date(sunday)
      date.setUTCDate(date.getUTCDate() + ((index + 6) % 7))
      return formatter.format(date)
    })

    assert.deepEqual(labels, expected, `Locale: ${locale}`)
  }
})

test('week start is midnight on the configured weekday', () => {
  const date = new Date(2026, 0, 4, 15, 30, 45, 500)

  const start = getWeekStartDate(date, 'saturday')

  assert.equal(start.getDay(), 6)
  assert.equal(start.getHours(), 0)
  assert.equal(start.getMinutes(), 0)
  assert.equal(start.getSeconds(), 0)
  assert.equal(start.getMilliseconds(), 0)
})

test('week start handles month and year boundaries', () => {
  const cases = [
    {
      input: new Date(2026, 0, 1, 12),
      expected: new Date(2025, 11, 27),
    },
    {
      input: new Date(2025, 11, 31, 23, 30),
      expected: new Date(2025, 11, 27),
    },
    {
      input: new Date(2026, 0, 3, 10),
      expected: new Date(2026, 0, 3),
    },
  ]

  for (const { input, expected } of cases) {
    assert.equal(
      getWeekStartDate(input, 'saturday').getTime(),
      expected.getTime(),
    )
  }
})

test('date range includes its start and excludes its end', () => {
  const date = new Date(2026, 0, 7, 14)
  const range = getWeekDateRange(date, 'saturday')

  assert.equal(range.startDate.getDay(), 6)
  assert.equal(range.endDateExclusive.getDay(), 6)

  assert.ok(date >= range.startDate)
  assert.ok(date < range.endDateExclusive)

  const expectedEnd = new Date(range.startDate)
  expectedEnd.setDate(expectedEnd.getDate() + 7)

  assert.equal(
    range.endDateExclusive.getTime(),
    expectedEnd.getTime(),
  )
})

test('date calculations do not mutate the input date', () => {
  const date = new Date(2026, 5, 18, 17, 42, 31, 250)
  const originalTime = date.getTime()

  getWeekStartDate(date, 'saturday')
  getWeekDateRange(date, 'saturday')

  assert.equal(date.getTime(), originalTime)
})

test('invalid dates are rejected', () => {
  const invalidDate = new Date(Number.NaN)

  assert.throws(
    () => getWeekStartDate(invalidDate, 'saturday'),
    RangeError,
  )

  assert.throws(
    () => getWeekDateRange(invalidDate, 'saturday'),
    RangeError,
  )
})

test('invalid weekday values are rejected at runtime', () => {
  assert.throws(
    () => getWeekdayOrder('invalid'),
    RangeError,
  )

  assert.throws(
    () => getWeekStartDate(new Date(), 'invalid'),
    RangeError,
  )

  assert.throws(
    () => getWeekDateRange(new Date(), 'invalid'),
    RangeError,
  )
})

test('calendar calculations work across multiple timezones', () => {
  const moduleUrl = pathToFileURL(
    resolve('src/app/config/calendar.ts'),
  ).href

  const script = `
    import assert from 'node:assert/strict'
    import {
      getWeekStartDate,
      getWeekDateRange,
    } from ${JSON.stringify(moduleUrl)}

    const date = new Date(2026, 0, 1, 12, 30)
    const originalTime = date.getTime()

    const start = getWeekStartDate(date, 'saturday')
    const range = getWeekDateRange(date, 'saturday')

    assert.equal(start.getDay(), 6)
    assert.equal(start.getHours(), 0)
    assert.ok(date >= range.startDate)
    assert.ok(date < range.endDateExclusive)
    assert.equal(date.getTime(), originalTime)
  `

  const timezones = [
    'UTC',
    'Africa/Algiers',
    'Europe/Paris',
    'America/New_York',
    'Asia/Tokyo',
  ]

  for (const timezone of timezones) {
    assert.doesNotThrow(() => {
      execFileSync(
        process.execPath,
        [
          '--experimental-strip-types',
          '--input-type=module',
          '-e',
          script,
        ],
        {
          encoding: 'utf8',
          env: { ...process.env, TZ: timezone },
          stdio: 'pipe',
        },
      )
    }, `Timezone: ${timezone}`)
  }
})

test('calendar weeks remain seven local days across daylight-saving changes', () => {
  const moduleUrl = pathToFileURL(
    resolve('src/app/config/calendar.ts'),
  ).href

  const script = `
    import assert from 'node:assert/strict'
    import { getWeekDateRange } from ${JSON.stringify(moduleUrl)}

    const cases = [
      {
        date: new Date(2026, 2, 10, 12),
        expectedHours: 167,
      },
      {
        date: new Date(2026, 10, 3, 12),
        expectedHours: 169,
      },
    ]

    for (const { date, expectedHours } of cases) {
      const range = getWeekDateRange(date, 'saturday')

      assert.equal(range.startDate.getDay(), 6)
      assert.equal(range.endDateExclusive.getDay(), 6)

      assert.equal(
        range.endDateExclusive.getTime() - range.startDate.getTime(),
        expectedHours * 60 * 60 * 1000,
      )
    }
  `

  execFileSync(
    process.execPath,
    [
      '--experimental-strip-types',
      '--input-type=module',
      '-e',
      script,
    ],
    {
      encoding: 'utf8',
      env: { ...process.env, TZ: 'America/New_York' },
      stdio: 'pipe',
    },
  )
})
