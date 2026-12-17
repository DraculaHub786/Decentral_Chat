import React from 'react';
import { Icon } from './Icon.jsx';

export function NavRail() {
  return (
    <nav className="nav-rail" id="navRail">
      <div className="nav-logo"><Icon name="lock" style={{ width: 20, height: 20 }} /></div>
      <div className="nav-rail-top">
        <div className="nav-avatar-wrap" onClick={() => window.openProfileSettings?.()} title="Your Profile">
          <div className="nav-avatar" id="navRailAvatar"><Icon name="user" /></div>
          <span className="nav-status-dot online" />
        </div>
      </div>
      <div className="nav-rail-menu">
        <button className="nav-rail-btn active" id="navBtnChats" title="Chats" onClick={() => window.switchNavSection?.('chats')}>
          <span className="nav-icon"><Icon name="chat" /></span>
          <span className="nav-label">Chats</span>
        </button>
        <button className="nav-rail-btn" id="navBtnContacts" title="Contacts" onClick={() => window.switchNavSection?.('contacts')}>
          <span className="nav-icon"><Icon name="users" /></span>
          <span className="nav-label">Contacts</span>
        </button>
        <button className="nav-rail-btn" id="navBtnCalls" title="Call History" onClick={() => window.switchNavSection?.('calls')}>
          <span className="nav-icon"><Icon name="phone" /></span>
          <span className="nav-label">Calls</span>
        </button>
        <button className="nav-rail-btn" id="navBtnSettings" title="Settings" onClick={() => window.openProfileSettings?.()}>
          <span className="nav-icon"><Icon name="sliders" /></span>
          <span className="nav-label">Settings</span>
        </button>
      </div>
      <div className="nav-rail-bottom">
        <button className="nav-rail-btn fullscreen-btn" id="fullscreenToggleBtn" title="Toggle Fullscreen" onClick={() => window.toggleFullScreen?.()} aria-label="Toggle Fullscreen">
          <span className="nav-icon" id="fullscreenIcon"><Icon name="expand" /></span>
        </button>
        <button className="nav-rail-btn theme-toggle-btn" id="themeToggleBtn" title="Toggle Theme (Dark / Light)" onClick={() => window.toggleTheme?.()}>
          <span className="nav-icon theme-icon" id="themeIcon"><Icon name="sun" /></span>
        </button>
        <button className="nav-rail-btn logout-btn" id="logoutBtn" title="Log Out" aria-label="Log Out" onClick={() => window.logout?.()}>
          <span className="nav-icon"><Icon name="out" /></span>
        </button>
      </div>
    </nav>
  );
}
