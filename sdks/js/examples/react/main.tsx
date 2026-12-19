import { createRoot } from 'react-dom/client';
import { Articles } from './Articles';

const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
createRoot(target).render(<Articles />);
