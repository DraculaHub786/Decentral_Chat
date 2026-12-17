import React from 'react';
import { Icon } from './Icon.jsx';

export function CallOverlay() {
  return (
    <div id="callOverlay" className="call-overlay">
      <div id="callInfo" className="call-info">
        <div className="call-avatar" id="callAvatar"><Icon name="user" /></div>
        <div className="call-name" id="callName">Contact Name</div>
        <div className="call-status" id="callStatus">Calling...</div>
        <div className="call-duration" id="callDuration" style={{ display: 'none' }}>00:00</div>
      </div>

      <video id="remoteVideo" autoPlay playsInline style={{ display: 'none' }} />
      <video id="localVideo" autoPlay playsInline muted style={{ display: 'none' }} />

      <div id="groupCallGrid" className="group-call-grid" style={{ display: 'none' }} />

      <div id="groupLocalVideo" className="group-call-local-preview" style={{ display: 'none' }}>
        <video id="groupLocalVideoElement" autoPlay playsInline muted />
      </div>

      <div className="call-controls">
        <div className="call-btn-wrap" id="answerCallWrap" style={{ display: 'none' }}>
          <button className="call-btn answer" id="answerCallBtn" onClick={() => window.answerCall?.()}><Icon name="phone" /></button>
          <span className="call-btn-label">Answer</span>
        </div>
        <div className="call-btn-wrap">
          <button className="call-btn mute" id="muteBtn" onClick={() => window.toggleMute?.()}><Icon name="mic" /></button>
          <span className="call-btn-label">Mute</span>
        </div>
        <div className="call-btn-wrap">
          <button className="call-btn end" id="endCallBtn" onClick={() => window.endCall?.()}><Icon name="phone" /></button>
          <span className="call-btn-label">End</span>
        </div>
        <div className="call-btn-wrap" id="videoToggleWrap" style={{ display: 'none' }}>
          <button className="call-btn mute" id="videoToggleBtn" onClick={() => window.toggleVideo?.()}><Icon name="video" /></button>
          <span className="call-btn-label">Camera</span>
        </div>
      </div>
    </div>
  );
}
