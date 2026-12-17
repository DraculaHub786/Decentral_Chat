import React, { useEffect } from 'react';
import { AuthScreen } from './components/AuthScreen.jsx';
import { CallOverlay } from './components/CallOverlay.jsx';
import { ChatArea } from './components/ChatArea.jsx';
import { EncryptionSplash } from './components/EncryptionSplash.jsx';
import { Modals } from './components/Modals.jsx';
import { NavRail } from './components/NavRail.jsx';
import { Sidebar } from './components/Sidebar.jsx';
import { SvgSprite } from './components/SvgSprite.jsx';
import { mountLegacyApp } from './runtime/legacyController.js';

export function App() {
  useEffect(() => {
    mountLegacyApp();
  }, []);

  return (
    <>
      <SvgSprite />

      <div className="spatial-orb orb-amber" aria-hidden="true" />
      <div className="spatial-orb orb-violet" aria-hidden="true" />
      <div className="spatial-orb orb-pearl" aria-hidden="true" />

      <div id="toastContainer" />

      <div id="connectionStatus" className="connection-status">
        <span id="statusIcon">●</span>
        <span id="statusText">Connecting...</span>
      </div>

      <AuthScreen />
      <EncryptionSplash />

      <div id="chatInterface">
        <div className="chat-container">
          <NavRail />
          <Sidebar />
          <ChatArea />
        </div>
      </div>

      <input type="file" id="videoInput" accept="video/*" style={{ display: 'none' }} />
      <input type="file" id="audioInput" accept="audio/*" style={{ display: 'none' }} />

      <CallOverlay />
      <Modals />
    </>
  );
}

export default App;
