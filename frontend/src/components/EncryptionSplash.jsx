import React from 'react';
import { Icon } from './Icon.jsx';

export function EncryptionSplash() {
  return (
    <div id="encryptionSplash" className="encryption-splash" style={{ display: 'none' }} aria-live="polite">
      <div className="splash-inner">
        <div className="logo splash-logo"><Icon name="lock" /></div>
        <h2 className="splash-title">Setting up encryption</h2>
        <p className="splash-subtitle">This only happens once per device</p>
        <div className="splash-card glass">
          <div className="splash-step pending" id="splashStepKeys">
            <span className="splash-step-icon" />
            <span className="splash-step-label">Generating your keys</span>
          </div>
          <div className="splash-step pending" id="splashStepSession">
            <span className="splash-step-icon" />
            <span className="splash-step-label">Securing your session</span>
          </div>
          <div className="splash-step pending" id="splashStepSync">
            <span className="splash-step-icon" />
            <span className="splash-step-label">Syncing your chats</span>
          </div>
        </div>
      </div>
    </div>
  );
}
