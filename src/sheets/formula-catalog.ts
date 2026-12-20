// Keep picker text, validation and the executable allowlist in one place.
const groups: Record<string, [string, string][]> = {
  Finance: [
    ['PMT(rate, periods, present, [future], [type])', 'Payment per period for a fixed-rate loan or annuity.'],
    ['FV(rate, periods, payment, [present], [type])', 'Future value of an investment.'],
    ['PV(rate, periods, payment, [future], [type])', 'Present value of a series of payments.'],
    ['NPER(rate, payment, present, [future], [type])', 'Number of payments required.'],
    ['RATE(periods, payment, present, [future], [type], [guess])', 'Interest rate per payment period.'],
    ['IPMT(rate, period, periods, present, [future], [type])', 'Interest portion of a payment.'],
    ['PPMT(rate, period, periods, present, [future], [type])', 'Principal portion of a payment.'],
    ['CUMIPMT(rate, periods, present, first, last, type)', 'Interest paid over a range of periods.'],
    ['CUMPRINC(rate, periods, present, first, last, type)', 'Principal paid over a range of periods.'],
    [
      'ISPMT(rate, period, periods, present)',
      'Interest for an equal-principal loan, starting at period zero.'
    ],
    ['NPV(rate, cashflows, ...)', 'Discount evenly spaced future payments starting in period one.'],
    ['IRR(cashflows, [guess])', 'Internal rate of return for regular cash flows.'],
    ['XNPV(rate, cashflows, dates)', 'Discount dated cash flows to the first date using a 365-day year.'],
    ['XIRR(cashflows, dates, [guess])', 'Annualized internal rate of return for dated cash flows.'],
    ['MIRR(cashflows, finance_rate, reinvest_rate)', 'Modified internal rate of return.'],
    ['EFFECT(nominal_rate, periods)', 'Effective annual rate after compounding.'],
    ['NOMINAL(effective_rate, periods)', 'Nominal annual rate before compounding.'],
    ['FVSCHEDULE(principal, rates)', 'Future value with a different rate in each period.'],
    ['RRI(periods, present, future)', 'Equivalent compound growth rate.'],
    ['PDURATION(rate, present, future)', 'Periods needed to reach a desired value.'],
    ['SLN(cost, salvage, life)', 'Straight-line depreciation per period.'],
    ['DB(cost, salvage, life, period, [months])', 'Fixed declining-balance depreciation.'],
    ['DDB(cost, salvage, life, period, [factor])', 'Double declining-balance depreciation.'],
    ['SYD(cost, salvage, life, period)', 'Sum-of-years’ digits depreciation.']
  ],
  Math: [
    ['SUM(values, ...)', 'Add numeric values.'],
    ['SUMIF(range, criterion, [sum_range])', 'Add entries matching a condition.'],
    ['SUMIFS(sum_range, range, criterion, ...)', 'Add entries matching every condition.'],
    ['SUMPRODUCT(range, ...)', 'Sum the products of corresponding entries.'],
    ['PRODUCT(values, ...)', 'Multiply values.'],
    ['ABS(number)', 'Absolute value.'],
    ['SIGN(number)', 'Negative, zero or positive sign.'],
    ['ROUND(number, digits)', 'Round to the nearest specified decimal place.'],
    ['ROUNDUP(number, digits)', 'Round away from zero.'],
    ['ROUNDDOWN(number, digits)', 'Round toward zero.'],
    ['INT(number)', 'Round down to an integer.'],
    ['TRUNC(number, [digits])', 'Remove decimal places toward zero.'],
    ['MOD(number, divisor)', 'Remainder after division.'],
    ['SQRT(number)', 'Square root.'],
    ['POWER(number, exponent)', 'Raise a number to a power.'],
    ['EXP(number)', 'Raise e to a power.'],
    ['LN(number)', 'Natural logarithm.'],
    ['LOG(number, [base])', 'Logarithm in the given base, default 10.'],
    ['LOG10(number)', 'Base-10 logarithm.'],
    ['PI()', 'Ratio of circumference to diameter.'],
    ['SIN(radians)', 'Sine of an angle.'],
    ['COS(radians)', 'Cosine of an angle.'],
    ['TAN(radians)', 'Tangent of an angle.']
  ],
  Statistics: [
    ['AVERAGE(values, ...)', 'Arithmetic mean.'],
    ['AVERAGEIF(range, criterion, [average_range])', 'Average entries matching a condition.'],
    ['MIN(values, ...)', 'Smallest numeric value.'],
    ['MAX(values, ...)', 'Largest numeric value.'],
    ['MEDIAN(values, ...)', 'Middle value of a sorted list.'],
    ['COUNT(values, ...)', 'Count numeric entries.'],
    ['COUNTA(values, ...)', 'Count nonempty entries.'],
    ['COUNTBLANK(range)', 'Count blank entries.'],
    ['COUNTIF(range, criterion)', 'Count matches for a condition.'],
    ['COUNTIFS(range, criterion, ...)', 'Count entries matching every condition.'],
    ['STDEV.S(values, ...)', 'Sample standard deviation.'],
    ['STDEV.P(values, ...)', 'Population standard deviation.'],
    ['VAR.S(values, ...)', 'Sample variance.'],
    ['VAR.P(values, ...)', 'Population variance.'],
    ['LARGE(range, rank)', 'Nth largest value.'],
    ['SMALL(range, rank)', 'Nth smallest value.']
  ],
  Logic: [
    ['IF(test, when_true, [when_false])', 'Choose between two results.'],
    ['IFERROR(value, fallback)', 'Use a fallback if a calculation fails.'],
    ['AND(tests, ...)', 'True if all tests pass.'],
    ['OR(tests, ...)', 'True if any test passes.'],
    ['NOT(test)', 'Reverse a logical value.'],
    ['TRUE()', 'Logical true.'],
    ['FALSE()', 'Logical false.'],
    ['ISNUMBER(value)', 'Check for a number.'],
    ['ISTEXT(value)', 'Check for text.'],
    ['ISBLANK(value)', 'Check for a blank.']
  ],
  Lookup: [
    ['VLOOKUP(key, table, column, [approximate])', 'Search the first column. Use FALSE for an exact match.'],
    ['HLOOKUP(key, table, row, [approximate])', 'Search the first row. Use FALSE for an exact match.'],
    [
      'XLOOKUP(key, search_range, result_range, [fallback])',
      'Return a corresponding entry for an exact match.'
    ],
    ['INDEX(range, row, [column])', 'Return a value by its one-based position.'],
    ['MATCH(key, range, [type])', 'Find a relative position. Use 0 for an exact match.']
  ],
  Dates: [
    ['DATE(year, month, day)', 'Create a date from its parts.'],
    ['TODAY()', 'Current local calendar date.'],
    ['YEAR(date)', 'Calendar year.'],
    ['MONTH(date)', 'Calendar month from 1 to 12.'],
    ['DAY(date)', 'Day of the month.'],
    ['DAYS(end_date, start_date)', 'Days between dates.'],
    ['EDATE(date, months)', 'Move a date by whole months.'],
    ['EOMONTH(date, months)', 'Last day of a month.']
  ],
  Text: [
    ['CONCAT(values, ...)', 'Join text and ranges.'],
    ['LEFT(text, [length])', 'Beginning of a text value.'],
    ['RIGHT(text, [length])', 'End of a text value.'],
    ['REPT(text, repetitions)', 'Repeat text.'],
    ['LEN(text)', 'Text length.'],
    ['LOWER(text)', 'Convert to lowercase.'],
    ['UPPER(text)', 'Convert to uppercase.'],
    ['TRIM(text)', 'Remove excess spaces.']
  ]
}

export const functions = Object.entries(groups).flatMap(([category, entries]) =>
  entries.map(([syntax, description]) => ({ name: syntax.split('(')[0], category, syntax, description }))
)
const definitions = new Map(
  functions.map(({ name, syntax, category }) => {
    const args = syntax
      .slice(name.length + 1, -1)
      .split(', ')
      .filter(Boolean)
    return [
      name,
      {
        category,
        min: args.filter((arg) => !arg.startsWith('[') && arg !== '...').length,
        max: args.includes('...') ? 255 : args.length
      }
    ]
  })
)
const aliases = new Map([
  ['STDEV', 'STDEV.S'],
  ['STDEVP', 'STDEV.P'],
  ['VAR', 'VAR.S'],
  ['VARP', 'VAR.P'],
  ['CONCATENATE', 'CONCAT']
])
export function signature(name: string) {
  const canonical = aliases.get(name) ?? name
  const bounds = definitions.get(canonical)
  return bounds && { name: canonical, ...bounds }
}
