import { address, type Cell, type Cells, type Format, type SheetData } from './model'

type Template = { title: string; description: string; create: () => SheetData }

const heading = (raw: string): Cell => ({ raw, bold: true })
const input = (value: number, format: Format = 'currency'): Cell => ({
  raw: String(value),
  format,
  italic: true
})
const formula = (expression: string, format: Format = 'currency', bold = false): Cell => ({
  raw: '=' + expression,
  format,
  ...(bold ? { bold } : {})
})
const total = (expression: string, format: Format = 'currency') => formula(expression, format, true)

// Row numbers here match the formula bar. Each invocation creates an independent, editable sheet.
function grid(title: string, widths: number[]) {
  const cells: Cells = {}
  function row(n: number, ...values: (string | Cell | null)[]) {
    values.forEach((value, col) => {
      if (value !== null) cells[address(n - 1, col)] = typeof value === 'string' ? { raw: value } : value
    })
  }
  row(1, heading(title), 'Sample figures', 'Italic inputs')
  return { row, data: { cells, widths: Object.fromEntries(widths.map((width, i) => [String(i), width])) } }
}

function loan() {
  const { row, data } = grid('Loan calculator', [195, 128, 125, 130, 130])
  row(2, heading('Fixed-rate loan'), null, null, heading('Find X'), heading('Example'))
  row(3, 'Principal', input(1200), null, 'Target cell', 'B7')
  row(4, 'Annual rate', input(0.06, 'percent'), null, 'Payment goal', { raw: '100', format: 'currency' })
  row(5, 'Term in months', input(12, 'integer'), null, 'Change cell', 'B3')

  row(7, heading('Monthly payment'), total('-PMT(B4/12,B5,B3)'))
  row(8, 'Total interest', formula('B9-B3'))
  row(9, heading('Total repaid'), total('B7*B5'))

  row(11, ...['First 12 months', 'Opening', 'Interest', 'Principal', 'Closing'].map(heading))
  for (let n = 12; n <= 23; n++) {
    row(
      n,
      'Month ' + (n - 11),
      formula(n === 12 ? '$B$3' : 'E' + (n - 1)),
      formula('B' + n + '*$B$4/12'),
      // Pay off the exact outstanding principal in the final month to avoid rounding residue.
      formula(`IF(${n - 11}>=$B$5,B${n},$B$7-C${n})`),
      formula(`B${n}-D${n}`)
    )
  }
  row(24, heading('First-year totals'), null, total('SUM(C12:C23)'), total('SUM(D12:D23)'))
  return data
}

function cashFlow() {
  const { row, data } = grid('Cash flow', [195, 122, 115, 136, 115, 115])
  row(3, 'Monthly sales growth', input(0.05, 'percent'), null, 'Supplies / sales', input(0.25, 'percent'))
  row(5, ...['Month', 'January', 'February', 'March', 'April', 'May'].map(heading))
  row(6, 'Basis', 'Actual', 'Actual', 'Projected', 'Projected', 'Projected')

  const months = ['B', 'C', 'D', 'E', 'F']
  const forecast = (make: (col: string, prev: string) => Cell) =>
    months.slice(2).map((col, i) => make(col, months[i + 1]))
  row(7, heading('Opening balance'), input(500), ...months.slice(0, -1).map((col) => formula(col + '20')))
  row(9, 'Sales receipts', input(800), input(900), ...forecast((_, prev) => formula(prev + '9*(1+$B$3)')))
  row(10, 'Other receipts', input(50), input(25), input(0), input(0), input(0))
  row(11, heading('Cash received'), ...months.map((c) => total(`SUM(${c}9:${c}10)`)))
  row(13, 'Supplies', input(200), input(225), ...forecast((c) => formula(c + '9*$E$3')))
  row(14, 'Rent', input(300), input(300), ...forecast((_, prev) => formula(prev + '14')))
  row(15, 'Other expenses', input(80), input(100), ...forecast((_, prev) => formula(prev + '15')))
  row(16, heading('Operating costs'), ...months.map((c) => total(`SUM(${c}13:${c}15)`)))
  row(17, heading('Operating cash flow'), ...months.map((c) => total(`${c}11-${c}16`, 'accounting')))
  row(19, 'Equipment purchases', input(0), input(0), input(250), input(0), input(0))
  row(20, heading('Closing balance'), ...months.map((c) => total(`${c}7+${c}17-${c}19`, 'accounting')))
  return data
}

function investment() {
  const { row, data } = grid('Investment analysis', [200, 126, 115, 115, 115, 115])
  row(3, 'Annual discount rate', input(0.08, 'percent'))
  row(4, 'Initial cost', input(1000))
  row(6, ...['Period', 'Today', 'Year 1', 'Year 2', 'Year 3', 'Year 4'].map(heading))
  row(7, 'Net cash flow', formula('-B4', 'accounting'), input(300), input(325), input(350), input(375))
  const periods = ['B', 'C', 'D', 'E', 'F']
  row(8, 'Cumulative cash flow', ...periods.map((c) => formula(`SUM($B$7:${c}7)`, 'accounting')))
  row(9, 'Present value', ...periods.map((c, i) => formula(`${c}7/(1+$B$3)^${i}`, 'accounting')))

  // Today's outlay belongs in IRR but is already at present value for NPV.
  row(11, heading('Net present value'), total('B7+NPV(B3,C7:F7)', 'accounting'))
  row(12, heading('Internal rate of return'), total('IRR(B7:F7)', 'percent'))
  row(13, heading('Total ROI'), total('IF(B4=0,"N/A",F8/B4)', 'percent'))
  row(14, 'Net gain', formula('F8', 'accounting'))
  row(15, 'Profitability index', formula('IF(B4=0,"N/A",SUM(C9:F9)/B4)', 'number'))
  return data
}

function budget() {
  const { row, data } = grid('Budget vs actual', [190, 125, 118, 125, 120])
  const costs: [string, number, number][] = [
    ['Housing', 650, 650],
    ['Groceries', 240, 255],
    ['Transport', 90, 70],
    ['Utilities', 105, 112],
    ['Subscriptions', 45, 38],
    ['Leisure', 95, 80],
    ['Other', 75, 60]
  ]
  row(3, ...['Monthly expense', 'Budget', 'Actual', 'Variance', 'Used'].map(heading))
  costs.forEach(([category, planned, actual], i) => {
    const n = i + 4
    row(
      n,
      category,
      input(planned),
      input(actual),
      formula(`B${n}-C${n}`, 'accounting'),
      formula(`IF(B${n}=0,"N/A",C${n}/B${n})`, 'percent')
    )
  })
  row(
    11,
    heading('Total expenses'),
    total('SUM(B4:B10)'),
    total('SUM(C4:C10)'),
    total('B11-C11', 'accounting'),
    total('IF(B11=0,"N/A",C11/B11)', 'percent')
  )
  row(13, ...['Monthly savings', 'Budget', 'Actual'].map(heading))
  row(14, 'Take-home pay', input(1600), input(1625))
  row(15, heading('Savings'), total('B14-B11', 'accounting'), total('C14-C11', 'accounting'))
  row(16, 'Savings rate', ...['B', 'C'].map((c) => formula(`IF(${c}14=0,"N/A",${c}15/${c}14)`, 'percent')))
  row(18, 'Positive variance', 'Under budget')
  row(19, 'Negative variance', 'Over budget')
  return data
}

function breakEven() {
  const { row, data } = grid('Break-even analysis', [205, 129, 119, 132, 128])
  row(3, 'Price per unit', input(18))
  row(4, 'Variable cost per unit', input(7))
  row(5, 'Fixed costs', input(250))
  row(6, 'Planned units', input(35, 'integer'))
  row(7, 'Target profit', input(200))

  row(9, 'Contribution per unit', formula('B3-B4'))
  row(10, 'Contribution margin', formula('IF(B3=0,"N/A",B9/B3)', 'percent'))
  row(11, heading('Break-even units'), total('IF(B9>0,ROUNDUP(B5/B9,0),"Unreachable")', 'integer'))
  row(
    12,
    heading('Units for target profit'),
    total('IF(B9>0,ROUNDUP((B5+B7)/B9,0),"Unreachable")', 'integer')
  )
  row(14, ...['Sales scenario', 'Units', 'Revenue', 'Total costs', 'Profit'].map(heading))
  const scenarios: [string, Cell][] = [
    ['Low demand', input(20, 'integer')],
    ['Plan', formula('B6', 'integer')],
    ['High demand', input(50, 'integer')]
  ]
  scenarios.forEach(([name, units], i) => {
    const n = 15 + i
    row(n, name, units, formula(`B${n}*$B$3`), formula(`$B$5+B${n}*$B$4`), total(`C${n}-D${n}`, 'accounting'))
  })
  return data
}

export const templates: Template[] = [
  {
    title: 'Loan calculator',
    description: 'Estimate monthly payments and interest. Try Find X to fit a payment to your budget.',
    create: loan
  },
  {
    title: 'Cash flow',
    description: 'Project operating cash flow and closing balances from two months of actuals.',
    create: cashFlow
  },
  {
    title: 'Investment analysis',
    description: 'Compare NPV, IRR and total ROI across four years of cash flows.',
    create: investment
  },
  {
    title: 'Budget vs actual',
    description: 'Track monthly expenses, spot overspending and compare savings rates.',
    create: budget
  },
  {
    title: 'Break-even analysis',
    description: 'Find the sales volume needed to cover costs or reach a profit target.',
    create: breakEven
  }
]
