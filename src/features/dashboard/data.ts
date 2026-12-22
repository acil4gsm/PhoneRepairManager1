export const repairs = [
  {
    id: 'RO-2026-001',
    customer: 'Ahmed Benali',
    device: 'iPhone 13 Pro',
    problem: 'Screen replacement',
    status: 'In Progress',
    amount: 12500,
  },
  {
    id: 'RO-2026-002',
    customer: 'Sara Mohamed',
    device: 'Samsung S23',
    problem: 'Battery issue',
    status: 'Waiting for Parts',
    amount: 8000,
  },
  {
    id: 'RO-2026-003',
    customer: 'Karim Ali',
    device: 'Xiaomi Redmi Note 12',
    problem: 'Charging port',
    status: 'Ready for Pickup',
    amount: 4500,
  },
  {
    id: 'RO-2026-004',
    customer: 'Nadia Hassan',
    device: 'iPhone 11',
    problem: 'Software problem',
    status: 'Under Diagnosis',
    amount: 3000,
  },
]

export const revenueData = [
  { monthIndex: 0, revenue: 180000 },
  { monthIndex: 1, revenue: 220000 },
  { monthIndex: 2, revenue: 195000 },
  { monthIndex: 3, revenue: 280000 },
  { monthIndex: 4, revenue: 245000 },
  { monthIndex: 5, revenue: 340000 },
  { monthIndex: 6, revenue: 310000 },
]

// Values remain attached to their actual weekdays.
// The display order is controlled by the shared calendar utility.
export const repairData = [
  { weekday: 'monday', repairs: 8 },
  { weekday: 'tuesday', repairs: 12 },
  { weekday: 'wednesday', repairs: 9 },
  { weekday: 'thursday', repairs: 15 },
  { weekday: 'friday', repairs: 11 },
  { weekday: 'saturday', repairs: 18 },
  { weekday: 'sunday', repairs: 6 },
] as const
