/** The questions of a website form, and what counts as a good answer. The page, its small script and the server share this. */
export const questionKinds = {
  short: { name: 'Short text', info: 'One line' },
  long: { name: 'Long text', info: 'Several lines' },
  choice: { name: 'Choice', info: 'Pick one from a list' },
  email: { name: 'Email', info: 'Checked before sending' },
  phone: { name: 'Phone', info: 'Opens the number keys' },
  date: { name: 'Date', info: 'Shows a calendar' }
} as const;
export type QuestionKind = keyof typeof questionKinds;
export type Question = {
  id: string;
  label: string;
  kind: QuestionKind;
  required?: true;
  choices?: string[];
  /** The field of the collection that keeps the answers */
  field?: string;
};
export const limits: Record<QuestionKind, number> = { short: 200, long: 4000, choice: 120, email: 254, phone: 40, date: 10 };
export const maxQuestions = 20;

const words = {
  en: {
    optional: 'optional',
    choose: 'Choose one',
    Contact: 'Send',
    Signup: 'Subscribe',
    Registration: 'Register',
    Consent: 'Send',
    sending: 'Sending…',
    thanks: 'Thank you.',
    failed: 'Your answers could not be sent. They are still here. Try again in a moment.',
    busy: 'Too many answers were sent from here. Wait a minute, then try again.',
    offline: 'You are offline, so your answers were not sent. They are still here. Send them when you have a connection.',
    write: 'Write to us',
    script: 'This form needs JavaScript.',
    empty: 'Answer this question.',
    email: 'Enter an email address, such as name@example.com.',
    phone: 'Enter a phone number, such as +84 912 345 678.',
    date: 'Choose a date.',
    choice: 'Choose one from the list.',
    long: 'This answer is too long.',
    consent: 'Tick this box to send the form.'
  },
  vi: {
    optional: 'không bắt buộc',
    choose: 'Chọn một mục',
    Contact: 'Gửi',
    Signup: 'Đăng ký',
    Registration: 'Đăng ký',
    Consent: 'Gửi',
    sending: 'Đang gửi…',
    thanks: 'Cảm ơn bạn.',
    failed: 'Chưa gửi được. Câu trả lời của bạn vẫn còn đây. Hãy thử lại sau giây lát.',
    busy: 'Có quá nhiều câu trả lời được gửi từ đây. Hãy đợi một phút rồi thử lại.',
    offline: 'Bạn đang ngoại tuyến nên câu trả lời chưa được gửi. Nội dung vẫn còn đây. Hãy gửi khi có mạng trở lại.',
    write: 'Viết cho chúng tôi',
    script: 'Biểu mẫu này cần JavaScript.',
    empty: 'Hãy trả lời câu hỏi này.',
    email: 'Hãy nhập địa chỉ email, ví dụ ten@example.com.',
    phone: 'Hãy nhập số điện thoại, ví dụ +84 912 345 678.',
    date: 'Hãy chọn một ngày.',
    choice: 'Hãy chọn một mục trong danh sách.',
    long: 'Câu trả lời này quá dài.',
    consent: 'Hãy đánh dấu vào ô này để gửi.'
  }
};
export type Words = (typeof words)['en'];
/** What a form says to visitors, in the language of the website. */
export const wordsFor = (lang = 'en'): Words => (/^vi\b/i.test(lang) ? words.vi : words.en);

export type Fault = 'empty' | 'email' | 'phone' | 'date' | 'choice' | 'long';
/** What is wrong with one answer, or null. */
export function fault(q: Pick<Question, 'kind' | 'required' | 'choices'>, answer: string): Fault | null {
  const text = answer.trim();
  if (!text) return q.required ? 'empty' : null;
  if (text.length > limits[q.kind]) return 'long';
  if (q.kind === 'email') return /^[^\s@,;<>"]+@[^\s@,;<>".]+(?:\.[^\s@,;<>".]+)+$/.test(text) ? null : 'email';
  if (q.kind === 'phone') return /^[+\d\s().-]+$/.test(text) && text.replace(/\D/g, '').length >= 6 ? null : 'phone';
  if (q.kind === 'date') return /^\d{4}-\d{2}-\d{2}$/.test(text) && Number.isFinite(Date.parse(text)) ? null : 'date';
  if (q.kind === 'choice') return !q.choices || q.choices.includes(text) ? null : 'choice';
  return null;
}
