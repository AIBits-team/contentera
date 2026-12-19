import { createRoot } from 'react-dom/client';
import { IonApp, IonContent, IonPage, setupIonicReact } from '@ionic/react';
import '@ionic/react/css/core.css';
import { Articles } from '../react/Articles';

setupIonicReact();
const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
createRoot(target).render(
  <IonApp>
    <IonPage>
      <IonContent className="ion-padding"><Articles /></IonContent>
    </IonPage>
  </IonApp>
);
